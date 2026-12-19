export const INSTRUMENTS = ["piano", "reviewer", "violin", "cello", "bass", "timpani", "flute", "clarinet", "trumpet", "harp", "horn", "tuba"] as const;
export type Instrument = (typeof INSTRUMENTS)[number];
