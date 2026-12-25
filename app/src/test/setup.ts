import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { kept } from "../useKept";

afterEach(() => {
  cleanup();
  kept.clear();
  vi.useRealTimers();
});
