import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import MenuBar from "./MenuBar";
import { watchForUpdates } from "./updates";

try { localStorage.removeItem("assieme.theme"); } catch { /* the old in-app override: Assieme now follows the Mac */ }
// The main window checks; the menu bar panel is a second page of the same app.
if (location.search !== "?menu" && !import.meta.env.DEV) watchForUpdates();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {location.search === "?menu" ? <MenuBar /> : <App />}
  </React.StrictMode>,
);
