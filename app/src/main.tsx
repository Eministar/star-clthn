import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";

// Mica only exists inside the Tauri window; plain browsers get an opaque fallback.
if (!("__TAURI_INTERNALS__" in window)) document.documentElement.classList.add("no-mica");

// Suppress the WebView's own context menu except on text inputs (native-feeling app).
window.addEventListener("contextmenu", (e) => {
  const t = e.target as HTMLElement;
  if (!t.closest("input, textarea")) e.preventDefault();
});

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
