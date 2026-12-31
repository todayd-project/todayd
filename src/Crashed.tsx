// What the window shows when the page fails to draw, in place of a blank
// screen: the error and where it was thrown, to read off the phone (a
// release build has no DevTools), and a way back. React unmounts the whole
// tree on an error no component catches; this class component is React's
// way to catch one (an "error boundary": hooks have no equivalent).

import { Component, type ReactNode } from "react";
import { t } from "./i18n";

type State = { error: Error | null };

export class Crashed extends Component<{ children: ReactNode }, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: Error): State {
    return { error };
  }

  componentDidCatch(error: Error, info: { componentStack?: string | null }) {
    console.error("todayd: the page failed to draw", error, info.componentStack);
    this.setState({ error: Object.assign(error, { where: info.componentStack ?? "" }) });
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    const where = (error as Error & { where?: string }).where ?? "";
    return (
      <div className="flex h-full flex-col gap-3 overflow-auto bg-bg p-4 text-fg select-text">
        <p className="font-medium">{t("Something went wrong drawing this page.")}</p>
        <p className="text-danger">{error.message}</p>
        <button className="self-start rounded border border-line px-3 py-1.5 hover:bg-hover" onClick={() => window.location.reload()}>
          {t("Reload")}
        </button>
        <pre className="text-xs whitespace-pre-wrap text-muted">{`${error.stack ?? ""}\n${where}`}</pre>
      </div>
    );
  }
}
