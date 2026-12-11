/** The two pieces every Settings pane is built from: a row, and the heading of a pane. */
export function Row({ title, sub, children }: { title: React.ReactNode; sub?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-text"><b>{title}</b>{sub && <span>{sub}</span>}</div>
      {children}
    </div>
  );
}

export function Head({ title, children }: { title: string; children: React.ReactNode }) {
  return <div className="set-head"><h1>{title}</h1><p>{children}</p></div>;
}
