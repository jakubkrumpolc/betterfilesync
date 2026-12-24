pub mod compare;
pub mod engine;
pub mod excludes;
pub mod exec;
pub mod fs;
pub mod guards;
mod kept;
pub mod log;
pub mod model;
pub mod paths;
pub mod plan;
pub mod platform;
pub mod restore;
pub mod scan;
pub mod selection;
pub mod state;
pub mod summary;
#[cfg(test)]
pub(crate) mod testutil;

// The facade and the types its callers work with.
pub use compare::{Action, Comparison, ConflictKind, Item, Note, Way};
pub use engine::{
    CompareError, CompareRequest, Compared, Engine, ScanProgress, SyncError, wait_until_reachable,
};
pub use exec::{
    Control, DoneCounts, Event, EventSink, ExecOptions, NullSink, OpOutcome, Problem, RunEnd,
    RunReport,
};
pub use fs::ProblemKind;
pub use guards::Guard;
pub use model::{Kind, Mode, PerSide, Side};
pub use paths::{Key, RelPath};
pub use plan::{Op, OpKind, Plan};
pub use platform::{Device, DeviceInfo, DeviceKind, FolderRef, Location, Platform, Space};
pub use scan::{BlockReason, Blocked};
pub use selection::{Resolution, Selection};
pub use summary::{
    Category, Count, FolderRow, ItemQuery, ItemRow, Summary, Totals, Warning, folder_rows,
    query_items,
};
