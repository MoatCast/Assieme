/** A practice choice: group and rule keys are on unless false; bigger-team keys are on only when true. */
export type Choice = Record<string, boolean>;

export const ruleCount = (n: number) => (n === 1 ? "1 rule" : `${n} rules`);
