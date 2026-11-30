import ReactDOM from "react-dom/client";

import "./styles/index.css";
import { AppPicker } from "./dock/AppPicker";
import { DockRoot } from "./dock/DockRoot";
import { MenuBar } from "./menubar/MenuBar";
import { NetworkPanel } from "./dock/NetworkPanel";
import { WidgetRoot } from "./shell/WidgetRoot";

// Every window loads the same bundle; the query string selects the surface.
const params = new URLSearchParams(window.location.search);
const kind = params.get("kind") ?? "clock";
const id = params.get("id") ?? "clock-1";

const container = document.getElementById("root");
if (container) {
  // StrictMode is intentionally off: double-invoked effects would start two
  // intervals and two IPC subscriptions per window (docs/02 §2).
  ReactDOM.createRoot(container).render(
    kind === "dock" ? (
      <DockRoot />
    ) : kind === "picker" ? (
      <AppPicker />
    ) : kind === "network" ? (
      <NetworkPanel />
    ) : kind === "menubar" ? (
      <MenuBar />
    ) : (
      <WidgetRoot kind={kind} id={id} />
    ),
  );
}
