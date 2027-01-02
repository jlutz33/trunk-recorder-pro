// A newer release: what the sidebar's "v… available" badge opens. The version running and the new
// one, and how to install it here: in Docker the command to run on the host; else where the update
// helper downloaded it to, or its download for the recorder's computer. Nothing is installed from here.

import { Modal } from "./Identify.tsx";
import { CopyButton } from "./inputs.tsx";
import type { NewerRelease } from "./protocol.ts";

/** What makes the container again from the newest image (docs/install/docker.md, Everyday commands). */
const DOCKER_UPDATE = "docker compose pull && docker compose up -d";

export function UpdatePanel(props: { running: string; update: NewerRelease; docker: boolean; onClose: () => void }) {
  const { update, docker } = props;
  const got = docker ? undefined : update.download;
  // (Not to be downloaded twice: the link is for when the helper has none, or couldn't.)
  const file = docker || got?.state === "ready" || got?.state === "downloading" ? undefined : update.file;
  return (
    <Modal title={`v${update.version} is available`} onClose={props.onClose}>
      <p className="muted">This recorder runs {props.running ? `v${props.running}` : "an older version"}. Updating keeps your settings and recordings; recording stops while the recorder restarts.</p>
      {docker && <Copied text={DOCKER_UPDATE}>On the computer that runs Docker, in the folder with your docker-compose.yml:</Copied>}
      {got?.state === "ready" && <Copied text={got.path}>Downloaded, ready to install. On the recorder's computer:</Copied>}
      {got?.state === "downloading" && <p className="muted">Downloading it to the recorder's computer…</p>}
      {got?.state === "failed" && <p className="muted">Not downloaded: {got.why}</p>}
      <div className="row">
        {file && (
          <a className="btn" href={file.url} title={file.name}>
            Download for the recorder's computer
          </a>
        )}
        <a className={file ? "btn ghost" : "btn"} href={update.url} target="_blank" rel="noreferrer">
          {docker || file || got ? "Release notes" : "Release notes and downloads"}
        </a>
        <span className="spacer" />
        <button className="btn ghost" onClick={props.onClose} autoFocus>
          Close
        </button>
      </div>
    </Modal>
  );
}

/** `text`, to copy, and what it is. */
function Copied(props: { text: string; children: string }) {
  return (
    <>
      <p>{props.children}</p>
      <div className="update-cmd">
        <pre>{props.text}</pre>
        <CopyButton text={props.text} />
      </div>
    </>
  );
}
