import { vi, type Mock } from "vitest";

type Bridge = typeof import("../bridge");
type Pure = "isNotAvailableYet" | "fieldOf" | "ELSEWHERE" | "NotAvailableYet";

const { isNotAvailableYet, fieldOf, ELSEWHERE, NotAvailableYet, ...rest } = await vi.importActual<Bridge>("../bridge");

/** Every call of the bridge as a `vi.fn()` that answers undefined until the test says what it answers. */
export const b = Object.fromEntries(Object.keys(rest).map((name) => [name, vi.fn()])) as Record<Exclude<keyof Bridge, Pure>, Mock>;

/** The whole mocked module, with the real pure helpers and constants. In a test file:
 *  `vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);` */
export const bridgeMock = { ...b, isNotAvailableYet, fieldOf, ELSEWHERE, NotAvailableYet };
