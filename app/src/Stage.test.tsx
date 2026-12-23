import { expect, test } from "vitest";
import { stageFit, W } from "./Stage";

test("the stage fills its box in whole pixels, and a narrow box cuts the sides but never the podium", () => {
  expect(stageFit(2 * W)).toEqual({ k: 2, x0: 0 });
  expect(stageFit(2 * W + 40)).toEqual({ k: 2, x0: 20 }); // spare width shared on both sides
  expect(stageFit(3 * W).k).toBe(3);
  for (const width of [400, 640]) {
    const { k, x0 } = stageFit(width);
    expect(k).toBe(2);
    expect(x0).toBeLessThan(0);
    expect(x0).toBeGreaterThanOrEqual(width - 2 * W); // no empty space at the right
    expect((351 - 19) * k + x0).toBeGreaterThanOrEqual(0);
    expect((351 + 19) * k + x0).toBeLessThanOrEqual(width);
  }
});
