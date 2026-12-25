//! Has the system start FastFileSync when a scheduled transfer is due.

use crate::views::When;
use chrono::NaiveDateTime;
use std::io;
use std::path::PathBuf;

/// Starts the app for the schedule whose id follows.
pub const SCHEDULED_ARG: &str = "--scheduled";
/// The data folder, for an app that was started with one of its own.
pub const DATA_DIR_ARG: &str = "--data-dir";
/// Only takes every schedule away from the system, for the uninstaller.
pub const REMOVE_ARG: &str = "--remove-schedules";

pub trait Tasks: Send + Sync {
    /// Has the app started for `id` at `when`, from `first` on. Replaces
    /// what there was for `id`.
    fn set(&self, id: &str, when: &When, first: NaiveDateTime) -> io::Result<()>;
    /// No error when there is none.
    fn remove(&self, id: &str) -> io::Result<()>;
    /// Whether there is one for `id`, and it starts this app.
    fn is_set(&self, id: &str) -> io::Result<bool>;
}

/// For tests, and where there is nothing to start the app.
pub struct NoTasks;

impl Tasks for NoTasks {
    fn set(&self, _: &str, _: &When, _: NaiveDateTime) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove(&self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn is_set(&self, _: &str) -> io::Result<bool> {
        Ok(true)
    }
}

/// The folder of the Task Scheduler for the app with this identifier. A test
/// copy has its own, so it never touches those of the real app.
pub fn folder_name(identifier: &str) -> &str {
    match identifier {
        "com.fastfilesync.desktop" => "FastFileSync",
        other => other,
    }
}

/// Windows' Task Scheduler, for the signed-in user.
pub struct SystemTasks {
    /// All tasks are in this folder.
    pub folder: String,
    pub exe: PathBuf,
    /// Set when the app was started with a data folder of its own.
    pub data_dir: Option<PathBuf>,
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl SystemTasks {
    fn command(&self) -> String {
        format!(
            "<Command>{}</Command>",
            escaped(&self.exe.to_string_lossy())
        )
    }

    fn arguments(&self, id: &str) -> String {
        let mut args = format!("{SCHEDULED_ARG} {id}");
        if let Some(dir) = &self.data_dir {
            // A `\` before the closing quote would escape it.
            let dir = dir.to_string_lossy();
            args += &format!(" {DATA_DIR_ARG} \"{}\"", dir.trim_end_matches('\\'));
        }
        format!("<Arguments>{}</Arguments>", escaped(&args))
    }

    /// Only for the signed-in user and without more rights, as the app always
    /// runs. A time missed while the PC was off is made up for. The elements
    /// must be in this order.
    fn xml(&self, id: &str, when: &When, first: NaiveDateTime) -> String {
        let days: String = when
            .days
            .iter()
            .filter_map(|d| DAYS.get(usize::from(*d)))
            .map(|d| format!("<{d} />"))
            .collect();
        let start = first.format("%Y-%m-%dT%H:%M:%S");
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Starts FastFileSync for a scheduled transfer. Change it in FastFileSync.</Description></RegistrationInfo>
  <Triggers>
    <CalendarTrigger>
      <StartBoundary>{start}</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByWeek><DaysOfWeek>{days}</DaysOfWeek><WeeksInterval>1</WeeksInterval></ScheduleByWeek>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>{}{}</Exec>
  </Actions>
</Task>"#,
            self.command(),
            self.arguments(id),
        )
    }
}

#[cfg(windows)]
mod windows_tasks {
    use super::{NaiveDateTime, SystemTasks, Tasks, When};
    use std::io;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::TaskScheduler::{
        ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_ENUM_HIDDEN,
        TASK_LOGON_INTERACTIVE_TOKEN, TaskScheduler,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::{BSTR, Error, Result};

    /// COM on this thread, until dropped.
    struct Com(bool);

    impl Com {
        fn start() -> Com {
            // Fails when the thread has it in another way, which is as good.
            Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn is_missing(e: &Error) -> bool {
        [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND]
            .iter()
            .any(|c| e.code() == c.to_hresult())
    }

    fn found<T>(result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(it) => Ok(Some(it)),
            Err(e) if is_missing(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }

    impl SystemTasks {
        /// Runs `f` with the folder all are in, and with ours in it, if it
        /// is there.
        fn with<T>(
            &self,
            f: impl FnOnce(&ITaskFolder, Option<ITaskFolder>) -> Result<T>,
        ) -> io::Result<T> {
            let _com = Com::start();
            let run = || {
                let none = VARIANT::default();
                let service: ITaskService =
                    unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }?;
                unsafe { service.Connect(&none, &none, &none, &none) }?;
                let root = unsafe { service.GetFolder(&BSTR::from("\\")) }?;
                let ours = found(unsafe { root.GetFolder(&BSTR::from(self.folder.as_str())) })?;
                f(&root, ours)
            };
            run().map_err(io::Error::from)
        }

        /// Takes all of them away, and the folder.
        pub fn remove_all(&self) -> io::Result<()> {
            self.with(|root, ours| {
                let Some(ours) = ours else { return Ok(()) };
                let tasks = unsafe { ours.GetTasks(TASK_ENUM_HIDDEN.0) }?;
                // From the last, so the others keep their place.
                for i in (1..=unsafe { tasks.Count() }?).rev() {
                    let task = unsafe { tasks.get_Item(&VARIANT::from(i)) }?;
                    unsafe { ours.DeleteTask(&task.Name()?, 0) }?;
                }
                unsafe { root.DeleteFolder(&BSTR::from(self.folder.as_str()), 0) }
            })
        }
    }

    impl Tasks for SystemTasks {
        fn set(&self, id: &str, when: &When, first: NaiveDateTime) -> io::Result<()> {
            self.with(|root, ours| {
                let none = VARIANT::default();
                let name = BSTR::from(self.folder.as_str());
                let ours = match ours {
                    Some(ours) => ours,
                    None => unsafe { root.CreateFolder(&name, &none) }?,
                };
                let xml = BSTR::from(self.xml(id, when, first));
                unsafe {
                    ours.RegisterTask(
                        &BSTR::from(id),
                        &xml,
                        TASK_CREATE_OR_UPDATE.0,
                        &none,
                        &none,
                        TASK_LOGON_INTERACTIVE_TOKEN,
                        &none,
                    )
                }?;
                Ok(())
            })
        }

        fn remove(&self, id: &str) -> io::Result<()> {
            self.with(|_, ours| {
                let Some(ours) = ours else { return Ok(()) };
                found(unsafe { ours.DeleteTask(&BSTR::from(id), 0) }).map(|_| ())
            })
        }

        fn is_set(&self, id: &str) -> io::Result<bool> {
            self.with(|_, ours| {
                let Some(ours) = ours else { return Ok(false) };
                let Some(task) = found(unsafe { ours.GetTask(&BSTR::from(id)) })? else {
                    return Ok(false);
                };
                let xml = String::from_utf16_lossy(&unsafe { task.Xml() }?);
                // Windows writes the quotes in its own way.
                let plain = |xml: &str| xml.replace("&quot;", "\"");
                let xml = plain(&xml);
                Ok([self.command(), self.arguments(id)]
                    .iter()
                    .all(|part| xml.contains(&plain(part))))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn tasks(data_dir: Option<&str>) -> SystemTasks {
        SystemTasks {
            folder: "com.filesync.test".into(),
            exe: PathBuf::from(r"C:\Users\Ä & B\FastFileSync.exe"),
            data_dir: data_dir.map(PathBuf::from),
        }
    }

    fn weekdays() -> (When, NaiveDateTime) {
        let when = When {
            days: vec![0, 6],
            hour: 7,
            minute: 5,
        };
        let first = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        (when, first.and_hms_opt(7, 5, 0).unwrap())
    }

    #[test]
    fn a_task_starts_the_app_for_its_schedule_on_its_days() {
        let (when, first) = weekdays();
        let xml = tasks(None).xml("0a1b", &when, first);
        for part in [
            r"<Command>C:\Users\Ä &amp; B\FastFileSync.exe</Command>",
            "<Arguments>--scheduled 0a1b</Arguments>",
            "<StartBoundary>2026-12-27T07:05:00</StartBoundary>",
            "<DaysOfWeek><Monday /><Sunday /></DaysOfWeek>",
            "<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>",
        ] {
            assert!(xml.contains(part), "{part} is not in {xml}");
        }
    }

    #[test]
    fn a_data_folder_of_its_own_goes_along() {
        assert_eq!(
            tasks(Some("D:\\my data\\")).arguments("7"),
            "<Arguments>--scheduled 7 --data-dir &quot;D:\\my data&quot;</Arguments>"
        );
    }

    #[test]
    fn only_the_real_app_uses_its_folder() {
        assert_eq!(folder_name("com.fastfilesync.desktop"), "FastFileSync");
        assert_eq!(
            folder_name("com.filesync.livetest"),
            "com.filesync.livetest"
        );
    }

    /// Makes tasks in this computer's Task Scheduler, far in the future and
    /// in a folder of their own, and takes them away again.
    #[cfg(windows)]
    #[test]
    #[ignore = "changes the Task Scheduler of this computer"]
    fn windows_takes_the_tasks_and_gives_them_back() {
        struct Clean(SystemTasks);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = self.0.remove_all();
            }
        }
        let clean = Clean(tasks(Some(r"D:\my data")));
        let tasks = &clean.0;
        let (when, _) = weekdays();
        let first = NaiveDate::from_ymd_opt(2090, 1, 1).unwrap();
        let first = first.and_hms_opt(7, 5, 0).unwrap();
        assert!(!tasks.is_set("a").unwrap());
        tasks.remove("a").unwrap();
        tasks.set("a", &when, first).unwrap();
        tasks.set("a", &when, first).unwrap();
        tasks.set("b", &when, first).unwrap();
        assert!(tasks.is_set("a").unwrap());
        let moved = SystemTasks {
            folder: tasks.folder.clone(),
            exe: PathBuf::from(r"C:\elsewhere\FastFileSync.exe"),
            data_dir: tasks.data_dir.clone(),
        };
        assert!(!moved.is_set("a").unwrap());
        tasks.remove("a").unwrap();
        assert!(!tasks.is_set("a").unwrap());
        assert!(tasks.is_set("b").unwrap());
        tasks.remove_all().unwrap();
        assert!(!tasks.is_set("b").unwrap());
        tasks.remove_all().unwrap();
    }
}
