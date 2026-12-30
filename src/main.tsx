import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { Crashed } from "./Crashed";
import { api } from "./api";
import { holdPlace, holdScale, isIOS, isPhone } from "./device";
import { watchPresence } from "./present";
// The app's own fonts, upright and italic (latin, greek, cyrillic,
// vietnamese; about 1 MB in all): Inter for the text, JetBrains Mono for
// code, Source Serif 4 for the day's two words. No computer or phone is
// counted on to have a font: named and not shipped, each fell back to its
// system's, with other widths and other line breaks (the developer's two
// screenshots, 2026-12-11). `fonts.test.ts` holds index.css to these.
import "@fontsource-variable/inter/wght.css";
import "@fontsource-variable/inter/wght-italic.css";
import "@fontsource-variable/jetbrains-mono/wght.css";
import "@fontsource-variable/jetbrains-mono/wght-italic.css";
import "@fontsource-variable/source-serif-4/wght.css";
import "@fontsource-variable/source-serif-4/wght-italic.css";
import "./index.css";

// Once for the window, outside React: a private pod's session is kept by
// what I do here, not by the app being open.
watchPresence(() => void api.podPresent().catch(() => {}));

if (isPhone) holdScale(document);
if (isIOS) holdPlace(window);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Crashed>
      <App />
    </Crashed>
  </React.StrictMode>,
);
