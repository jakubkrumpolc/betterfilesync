import { type Dispatch, type FormEvent, type RefObject, useEffect, useRef, useState } from "react";
import { useApi } from "../../api";
import type { DeviceTile } from "../../bindings/DeviceTile";
import type { Side } from "../../bindings/Side";
import { Button, Dialog } from "../../components/controls";
import { Icon } from "../../components/Icon";
import { subscription } from "../../lib/subscribe";
import { isUncPath, NETWORK_PATH_HINT, tileSpaceText } from "../../lib/text";
import type { Action } from "../../state";
import "./chooser.css";
import { DEVICE_ICONS } from "./FolderPanel";

/** Explorer's "Copy as path" puts quotes around the path. */
const cleanPath = (typed: string) =>
  typed
    .trim()
    .replace(/^"+|"+$/g, "")
    .trim();

/**
 * Picks the folder of one side. Give it `key={side}`: an answer from the
 * native picker is dropped once the chooser it was opened from has gone.
 */
export default function FolderChooser(p: {
  side: Side;
  dispatch: Dispatch<Action>;
  /** True while a native picker is open; outlives this chooser. */
  picking: RefObject<boolean>;
}) {
  const api = useApi();
  const [tiles, setTiles] = useState<DeviceTile[]>([]);
  const [listFailed, setListFailed] = useState(false);
  const [pickFailed, setPickFailed] = useState(false);
  const [typing, setTyping] = useState(false);
  const [typed, setTyped] = useState("");
  const [invalid, setInvalid] = useState(false);

  const open = useRef(false);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);

  useEffect(() => {
    let live = true;
    let asked = 0;
    const load = () => {
      const request = ++asked;
      api.listDevices().then(
        (devices) => {
          if (!live || request !== asked) return;
          setTiles(devices);
          setListFailed(false);
        },
        (error) => {
          console.error("FastFileSync: could not list the drives", error);
          if (live && request === asked) setListFailed(true);
        },
      );
    };
    load();
    const unsubscribe = subscription(api.onDrivesChanged(load));
    return () => {
      live = false;
      unsubscribe();
    };
  }, [api]);

  const close = () => p.dispatch({ type: "closeChooser" });

  const choose = (path: string) => {
    const panel = {
      path,
      status: { type: "checking" as const },
      memo: null,
      recentId: null,
      recentSide: null,
    };
    p.dispatch({ type: "setPanel", side: p.side, panel });
    close();
  };

  const pick = (start: string | null) => {
    if (p.picking.current) return;
    p.picking.current = true;
    setPickFailed(false);
    api
      .pickFolder(start)
      .then(
        (path) => {
          if (open.current && path !== null) choose(path);
        },
        (error) => {
          console.error("FastFileSync: could not open the folder picker", error);
          if (open.current) setPickFailed(true);
        },
      )
      .finally(() => {
        p.picking.current = false;
      });
  };

  const useTyped = (e: FormEvent) => {
    e.preventDefault();
    const path = cleanPath(typed);
    if (isUncPath(path)) choose(path);
    else setInvalid(true);
  };

  return (
    <Dialog title="Choose a folder" onClose={close}>
      {listFailed && (
        <p className="chooser-error" role="alert">
          Couldn't list your drives.
        </p>
      )}
      {pickFailed && (
        <p className="chooser-error" role="alert">
          Couldn't open the folder picker.
        </p>
      )}
      <div className="tiles">
        {tiles.map((tile) => (
          <button
            key={`${tile.device.kind} ${tile.root}`}
            type="button"
            className="tile"
            onClick={() => pick(tile.root)}
          >
            <Icon name={DEVICE_ICONS[tile.device.kind]} />
            <span className="tile-name">{tile.device.name}</span>
            <span className="tile-space">{tileSpaceText(tile.space)}</span>
            <span className="tile-root" title={tile.root}>
              {tile.root}
            </span>
          </button>
        ))}
      </div>
      <div className="tile-actions">
        <button
          type="button"
          className="tile tile-action"
          aria-expanded={typing}
          onClick={() => setTyping(true)}
        >
          <Icon name="link" />
          Type a network path…
        </button>
        <button type="button" className="tile tile-action" onClick={() => pick(null)}>
          <Icon name="folder" />
          Browse…
        </button>
      </div>
      {typing && (
        <form className="network-path" onSubmit={useTyped}>
          <input
            type="text"
            aria-label="Network path"
            aria-invalid={invalid}
            placeholder="\\server\share\folder"
            spellCheck={false}
            autoFocus
            value={typed}
            onChange={(e) => {
              setTyped(e.target.value);
              setInvalid(false);
            }}
          />
          <Button variant="primary" type="submit">
            Use this folder
          </Button>
          {invalid && (
            <p className="chooser-error" role="alert">
              {NETWORK_PATH_HINT}
            </p>
          )}
        </form>
      )}
    </Dialog>
  );
}
