import type { Category } from "../../bindings/Category";
import type { CompareView } from "../../bindings/CompareView";
import type { WarningView } from "../../bindings/WarningView";
import { Button } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { goneText, infoLines, RECENT_PROBLEM, settingsProblemText, warningText } from "../../lib/text";
import { sideNames } from "../../state";

/** The files list each warning's Review opens. */
const REVIEWS: Record<WarningView["type"], { categories: Category[]; title: string }> = {
  removes: { categories: ["remove"], title: "Files to remove" },
  replacesNewer: { categories: ["replacesNewer"], title: "Newer files to replace" },
  conflicts: { categories: ["conflict"], title: "Conflicts" },
};

const FOLDER_REMOVALS: (typeof REVIEWS)["removes"] = {
  categories: ["remove"],
  title: "Folders to remove",
};

/** What overwriting deletes. In Two-way, also the losers of conflicts. */
const GONE: Category[] = ["changed", "replacesNewer", "remove"];

/** The amber box of risks, then the lines about what will be left alone. */
export default function Warnings(p: {
  view: CompareView;
  onReview(categories: Category[], title: string): void;
}) {
  const { review, mode, options, settingsProblem, recentProblem } = p.view;
  const settings = settingsProblem && settingsProblemText(settingsProblem);
  const names = sideNames(p.view);
  const gone = goneText(p.view);
  const reviewButton = (categories: Category[], title: string) => (
    <Button variant="secondary" onClick={() => p.onReview(categories, title)}>
      Review
    </Button>
  );
  return (
    <>
      {(settings || gone || review.warnings.length > 0) && (
        <div className="warn">
          {settings && (
            <div className="warn-entry">
              <Icon name="warning" />
              <p>
                <b>{settings.strong}</b>
                {settings.rest}
                {settingsProblem === "unreadable"
                  ? " Compare again to retry."
                  : " Look through them in Settings."}
              </p>
            </div>
          )}
          {gone && (
            <div className="warn-entry">
              <Icon name="warning" />
              <p>
                <b>{gone.strong}</b>
                {gone.rest}
              </p>
              {reviewButton(mode === "twoWay" ? [...GONE, "conflict"] : GONE, "Files to replace or remove")}
            </div>
          )}
          {review.warnings.map((w, i) => {
            const text = warningText(w, names, mode, options.keepOld);
            const { categories, title } =
              w.type === "removes" && w.count === 0 ? FOLDER_REMOVALS : REVIEWS[w.type];
            return (
              <div className="warn-entry" key={i}>
                <Icon name="warning" />
                <div>
                  <p>
                    <b>{text.strong}</b>
                    {text.rest}
                  </p>
                  <p className="warn-files path">{text.files}</p>
                </div>
                {reviewButton(categories, title)}
              </div>
            );
          })}
        </div>
      )}
      {infoLines(review, names).map((line) => (
        <div className="info" key={line.title}>
          <Icon name="info" />
          <p>{line.text}</p>
          {reviewButton(line.categories, line.title)}
        </div>
      ))}
      {recentProblem !== null && (
        <div className="info" title={recentProblem}>
          <Icon name="info" />
          <p>{RECENT_PROBLEM}</p>
        </div>
      )}
    </>
  );
}
