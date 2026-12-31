import React from "react";
import ReactDOM from "react-dom/client";
import { api } from "./api";
import { currentLanguage, setLanguage } from "./i18n";
import { LanguagePick } from "./LanguagePick";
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

// The language is known before anything is drawn (i18n.tsx): one call to Rust, a few
// milliseconds. Unread, the app starts in English, as a new install does. The app's own modules
// are loaded only then, not imported above: a table of labels made as its module loads
// (`const THEMES = [[…, t("Light")]]`) is worded once, in the language set by then.
//
// A device where no language has been chosen is asked first, before the welcome screen and
// the tutorial (LanguagePick.tsx): the answer is saved, and the app starts in it.
const root = ReactDOM.createRoot(document.getElementById("root") as HTMLElement);

// Rust is told the language first: it words a day's title, and the first day is opened as the app is drawn.
function start() {
  void Promise.all([import("./App"), import("./Crashed"), api.setLanguage(currentLanguage()).catch(() => {})]).then(([{ default: App }, { Crashed }]) => {
    root.render(
      <React.StrictMode>
        <Crashed>
          <App />
        </Crashed>
      </React.StrictMode>,
    );
  });
}

api
  .getPrefs()
  .then((prefs) => {
    setLanguage(prefs.language);
    if (prefs.language_chosen) return start();
    const pick = (language: "en" | "ko") => {
      setLanguage(language);
      // Not saved (the config folder can't be written): the app starts in it all the same, and asks again next time.
      void api.setPref("language", language).catch(() => {}).finally(start);
    };
    root.render(<LanguagePick prefs={prefs} onPick={pick} />);
  })
  .catch(() => {
    setLanguage("en");
    start();
  });
