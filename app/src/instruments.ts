export const INSTRUMENTS = ["piano", "reviewer", "violin", "cello", "bass", "timpani", "flute", "clarinet", "trumpet"] as const;
export type Instrument = (typeof INSTRUMENTS)[number];
