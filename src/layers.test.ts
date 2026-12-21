import { describe, expect, it } from "vitest";
import { LAYER } from "./layers";

const z = (layer: string) => Number(/^z-(\d+)$/.exec(layer)![1]);

describe("layers", () => {
  it("are in order: a page over the page, search, a box, then menus and questions", () => {
    expect(z(LAYER.page)).toBeGreaterThan(10);
    expect(z(LAYER.search)).toBeGreaterThan(z(LAYER.page));
    expect(z(LAYER.box)).toBeGreaterThan(z(LAYER.search));
    expect(z(LAYER.top)).toBeGreaterThan(z(LAYER.box));
  });
});
