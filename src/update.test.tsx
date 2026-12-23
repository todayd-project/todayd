// @vitest-environment jsdom
//
// The app's own update (Update.tsx): the line above the search field, which shows only once a newer release is found, and
// Settings' row. Rust decides where the update is (update.rs); what each step says and does is looked at here.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UpdateStatus } from "./api";

vi.mock("./api", () => ({ api: {}, onUpdate: () => Promise.resolve(() => {}) }));
const { UpdateLine, UpdateRow } = await import("./Update");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let did: string[];
const actions = {
  check: () => did.push("check"),
  install: () => did.push("install"),
  restart: () => did.push("restart"),
  notes: () => did.push("notes"),
};
const at = (step: UpdateStatus["step"], version: string | null = null): UpdateStatus => ({ current: "0.2.0", step, version });

beforeEach(() => {
  did = [];
  document.body.innerHTML = "<div id=root></div>";
  root = createRoot(document.getElementById("root")!);
});
afterEach(() => act(() => root.unmount()));

const text = () => document.body.textContent;
const click = (label: string) =>
  act(async () => {
    [...document.querySelectorAll("button")].find((b) => b.textContent === label)!.click();
  });

describe("the line above the search field", () => {
  const line = (status: UpdateStatus | null) => act(async () => root.render(<UpdateLine status={status} actions={actions} />));

  it("is absent with nothing to say", async () => {
    for (const status of [null, at("off"), at("idle"), at("checking"), at("up_to_date"), at("failed")]) {
      await line(status);
      expect(document.querySelector("[data-update-line]"), status?.step).toBeNull();
    }
  });

  it("says the version found, installs it on a click, and offers the restart if it was held back", async () => {
    await line(at("available", "0.3.0"));
    expect(text()).toBe("New version (0.3.0) is available");
    await click("New version (0.3.0) is available");
    await line(at("updating", "0.3.0"));
    expect(text()).toBe("Updating…");
    expect(document.querySelector("button")).toBeNull();
    await line(at("ready", "0.3.0"));
    await click("Restart to finish");
    expect(did).toEqual(["install", "restart"]);
  });

  it("offers the update again after an install that failed", async () => {
    await line(at("failed", "0.3.0"));
    expect(text()).toBe("New version (0.3.0) is available");
  });
});

describe("Settings' row", () => {
  const row = (status: UpdateStatus | null) => act(async () => root.render(<UpdateRow status={status} actions={actions} />));

  it("says the version only in a build that doesn't update itself", async () => {
    await row(at("off"));
    expect(text()).toBe("Todayd 0.2.0");
    expect(document.querySelector("button")).toBeNull();
  });

  it("looks when asked and says what was found", async () => {
    await row(at("idle"));
    await click("Check for updates");
    await row(at("checking"));
    expect(text()).toBe("Todayd 0.2.0Checking…");
    await row(at("up_to_date"));
    expect(text()).toBe("Todayd 0.2.0Up to date");
    expect(did).toEqual(["check"]);
  });

  it("offers an update with its notes, then the restart", async () => {
    await row(at("available", "0.3.0"));
    expect(text()).toContain("0.3.0 is available");
    await click("What's new");
    await click("Update");
    await row(at("ready", "0.3.0"));
    await click("Restart to finish");
    expect(did).toEqual(["notes", "install", "restart"]);
  });

  it("says a failure and lets it be tried again", async () => {
    await row(at("failed"));
    expect(text()).toContain("Couldn't check");
    await click("Check for updates");
    await row(at("failed", "0.3.0"));
    expect(text()).toContain("Couldn't update");
    await click("Update");
    expect(did).toEqual(["check", "install"]);
  });
});
