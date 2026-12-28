// The weather by Today in the day list (DayList.tsx): the sun there becomes
// the sky over the city set in settings, a cloud with rain under it when it
// rains (the developer, 2026-12-28). Rust asks the weather service and says
// which kind of sky it is (`core/src/weather.rs`); this file has an icon
// for each kind and asks Rust when to look again.

import { useEffect, useState } from "react";
import { Cloud, CloudDrizzle, CloudFog, CloudLightning, CloudMoon, CloudRain, CloudSnow, CloudSun, Moon, Sun, type LucideIcon } from "lucide-react";
import { api, type Sky, type Weather } from "./api";

/** How often the weather is asked while the app is open; Rust asks the service at most every half hour. */
const ASK_EVERY = 30 * 60 * 1000;

/** A kind of sky's icon. */
export const SKY_ICONS: Record<Sky, LucideIcon> = {
  clear: Sun,
  partly_cloudy: CloudSun,
  cloudy: Cloud,
  fog: CloudFog,
  drizzle: CloudDrizzle,
  rain: CloudRain,
  snow: CloudSnow,
  thunder: CloudLightning,
};

/** The icon of the weather: the sun with none, and after sunset a moon where the sun would show. */
export function skyIcon(weather: Weather | null | undefined): LucideIcon {
  if (!weather) return Sun;
  if (weather.night && weather.sky === "clear") return Moon;
  if (weather.night && weather.sky === "partly_cloudy") return CloudMoon;
  return SKY_ICONS[weather.sky] ?? Sun;
}

/** Today's icon: the sky now, with its words as the tooltip; the sun while there is no weather. */
export function TodayIcon({ weather, size }: { weather?: Weather | null; size: number }) {
  const Icon = skyIcon(weather);
  const icon = <Icon size={size} className="shrink-0 text-accent" aria-hidden />;
  return weather ? (
    <span data-sky={weather.night ? `${weather.sky} night` : weather.sky} title={weather.said} className="grid shrink-0 place-items-center">
      {icon}
    </span>
  ) : (
    icon
  );
}

/**
 * A React hook: the weather in `city` (the preference), asked at the start,
 * when the city changes, when the window is come back to and every half
 * hour. `null` with no city, or while the weather isn't known.
 */
export function useWeather(city: string): Weather | null {
  const [weather, setWeather] = useState<Weather | null>(null);
  useEffect(() => {
    if (!city) {
      setWeather(null);
      return;
    }
    let current = true;
    const ask = () =>
      void api.weather().then(
        (now) => current && setWeather(now),
        () => {},
      );
    const onVisible = () => document.visibilityState === "visible" && ask();
    ask();
    const timer = window.setInterval(ask, ASK_EVERY);
    window.addEventListener("focus", ask);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      current = false;
      window.clearInterval(timer);
      window.removeEventListener("focus", ask);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [city]);
  return weather;
}
