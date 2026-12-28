// @vitest-environment jsdom
//
// The weather by Today (weather.tsx): an icon for each kind of sky, a moon
// after sunset, the sun with no weather; the hook that asks for it; and the
// City field in settings (Settings.tsx), which says when no city is found.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { CloudMoon, CloudRain, CloudSun, Moon, Sun } from "lucide-react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Sky, Weather } from "./api";

let now: Weather | null = null;
let asked = 0;
vi.mock("./api", () => ({
  api: {
    weather: () => {
      asked += 1;
      return Promise.resolve(now);
    },
  },
  isApiError: (e: unknown) => typeof e === "object" && e !== null && "message" in e,
}));
const { SKY_ICONS, skyIcon, TodayIcon, useWeather } = await import("./weather");
const { City } = await import("./Settings");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const sky = (kind: Sky, night = false): Weather => ({ sky: kind, night, said: `${kind} in Port Example` });

let root: Root;
let host: HTMLElement;
beforeEach(() => {
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  now = null;
  asked = 0;
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe("Today's icon", () => {
  it("is the sun with no weather, and the sky's own with it", () => {
    expect(skyIcon(null)).toBe(Sun);
    expect(skyIcon(sky("clear"))).toBe(Sun);
    expect(skyIcon(sky("partly_cloudy"))).toBe(CloudSun);
    expect(skyIcon(sky("rain"))).toBe(CloudRain);
    // Every kind Rust names has an icon, and no two kinds but the clear sky share the sun.
    const kinds: Sky[] = ["clear", "partly_cloudy", "cloudy", "fog", "drizzle", "rain", "snow", "thunder"];
    expect(Object.keys(SKY_ICONS).sort()).toEqual([...kinds].sort());
    expect(new Set(kinds.map((kind) => SKY_ICONS[kind])).size).toBe(kinds.length);
    // A kind this build doesn't know (a newer core): the sun, not a crash.
    expect(skyIcon(sky("hail" as Sky))).toBe(Sun);
  });

  it("is a moon after sunset where the sun would show", () => {
    expect(skyIcon(sky("clear", true))).toBe(Moon);
    expect(skyIcon(sky("partly_cloudy", true))).toBe(CloudMoon);
    expect(skyIcon(sky("rain", true))).toBe(CloudRain);
  });

  it("says the weather in its tooltip, and nothing with none", () => {
    act(() => root.render(<TodayIcon size={14} />));
    expect(host.querySelector("[data-sky]")).toBeNull();
    expect(host.querySelector("svg")).not.toBeNull();
    act(() => root.render(<TodayIcon size={14} weather={sky("snow", true)} />));
    const icon = host.querySelector<HTMLElement>("[data-sky]")!;
    expect([icon.dataset.sky, icon.title]).toEqual(["snow night", "snow in Port Example"]);
  });
});

describe("useWeather", () => {
  function Shown({ city }: { city: string }) {
    const weather = useWeather(city);
    return <p>{weather ? weather.said : "none"}</p>;
  }

  it("asks only with a city, again on coming back and every half hour", async () => {
    vi.useFakeTimers();
    await act(async () => root.render(<Shown city="" />));
    expect([asked, host.textContent]).toEqual([0, "none"]);
    now = sky("rain");
    await act(async () => root.render(<Shown city="Port Example" />));
    expect([asked, host.textContent]).toEqual([1, "rain in Port Example"]);
    now = sky("clear");
    await act(async () => void window.dispatchEvent(new Event("focus")));
    expect([asked, host.textContent]).toEqual([2, "clear in Port Example"]);
    now = sky("fog");
    await act(async () => void vi.advanceTimersByTime(30 * 60 * 1000));
    expect([asked, host.textContent]).toEqual([3, "fog in Port Example"]);
    // The city taken away: no weather, and no more asking.
    await act(async () => root.render(<Shown city="" />));
    await act(async () => void vi.advanceTimersByTime(60 * 60 * 1000));
    expect([asked, host.textContent]).toEqual([3, "none"]);
  });
});

describe("the City field", () => {
  const type = (input: HTMLInputElement, text: string) =>
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, text);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  const leave = (input: HTMLInputElement) => act(async () => void input.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));

  it("looks the city up when left, and says when there is none by that name", async () => {
    const set: string[] = [];
    const onChange = async (city: string) => {
      set.push(city);
      if (city === "Nowhereville") throw { kind: "not_found", message: "No city found by the name Nowhereville" };
    };
    await act(async () => root.render(<City value="" onChange={onChange} />));
    const input = host.querySelector<HTMLInputElement>("input")!;
    // Left as it was: nothing is looked up.
    await leave(input);
    expect(set).toEqual([]);
    type(input, "  Nowhereville ");
    await leave(input);
    expect(set).toEqual(["Nowhereville"]);
    expect(host.querySelector("[role=alert]")!.textContent).toBe("No city found by the name Nowhereville");
    // What was typed stays to be corrected, and typing takes the problem away.
    expect(input.value).toBe("  Nowhereville ");
    type(input, "Port Example");
    expect(host.querySelector("[role=alert]")).toBeNull();
    await leave(input);
    expect(set).toEqual(["Nowhereville", "Port Example"]);
    // The name comes back as the service has it.
    await act(async () => root.render(<City value="Port Example, Freedonia" onChange={onChange} />));
    expect(input.value).toBe("Port Example, Freedonia");
    // Emptied: no city.
    type(input, "");
    await leave(input);
    expect(set.at(-1)).toBe("");
  });
});
