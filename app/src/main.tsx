import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import MenuBar from "./MenuBar";
import { startOf } from "./start";
import { watchForUpdates } from "./updates";

try { localStorage.removeItem("assieme.theme"); } catch { /* the old in-app override: Assieme now follows the Mac */ }
// Team windows check; the menu bar panel is a second page of the same app.
const start = startOf(location.search);
if (!start.menu && !import.meta.env.DEV) watchForUpdates();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {start.menu ? <MenuBar /> : <App />}
  </React.StrictMode>,
);
