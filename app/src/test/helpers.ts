import { act, screen } from "@testing-library/react";

/** Lets pending promises and effects settle. */
export const flush = () => act(async () => {});

export const button = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;
