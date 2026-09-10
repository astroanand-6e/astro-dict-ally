import React from "react";
import ReactDOM from "react-dom/client";
import HarnessApp from "./HarnessApp";
import "@/App.css";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <HarnessApp />
  </React.StrictMode>,
);
