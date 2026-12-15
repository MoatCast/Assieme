import React from "react";
import ReactDOM from "react-dom/client";
import AgentWindow from "./AgentWindow";
import App from "./App";
import MenuBar from "./MenuBar";
import { startOf } from "./start";
import { watchForUpdates } from "./updates";

try { localStorage.removeItem("assieme.theme"); } catch { /* the old in-app override: Assieme now follows the Mac */ }
// Team windows check; the menu bar panel and an agent's own window are other pages of the same app.
const start = startOf(location.search);
const agent = start.team && start.agent ? { team: start.team, agent: start.agent } : null;
if (!start.menu && !agent && !import.meta.env.DEV) watchForUpdates();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {start.menu ? <MenuBar /> : agent ? <AgentWindow {...agent} /> : <App />}
  </React.StrictMode>,
);
