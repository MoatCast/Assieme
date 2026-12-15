/** What this window's address says it shows (`windows.rs` writes it): the menu bar panel, a team window, or with
 *  `agent` one agent's own window. */
export type Start = { menu: boolean; team: string | null; agent: string | null };

export const startOf = (search: string): Start => {
  const q = new URLSearchParams(search);
  return { menu: q.has("menu"), team: q.get("team"), agent: q.get("agent") };
};
