import ReactDOM from "react-dom/client";

import "./styles/index.css";
import { WidgetRoot } from "./shell/WidgetRoot";

// Each widget window is the same bundle; the query string selects the widget.
const params = new URLSearchParams(window.location.search);
const kind = params.get("kind") ?? "clock";
const id = params.get("id") ?? "clock-1";

const container = document.getElementById("root");
if (container) {
  // StrictMode is intentionally off: double-invoked effects would start two
  // intervals and two IPC subscriptions per widget (docs/02 §2).
  ReactDOM.createRoot(container).render(<WidgetRoot kind={kind} id={id} />);
}
