export function splitHistoryMatch(text: string, term: string) {
  const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text.split(new RegExp(`(${escaped})`, "giu"));
}

export function HistoryHighlight({
  text,
  term,
}: {
  text: string;
  term?: string;
}) {
  if (!term) return <>{text}</>;
  return (
    <>
      {splitHistoryMatch(text, term).map((part, i) =>
        i % 2 ? <mark key={i}>{part}</mark> : part,
      )}
    </>
  );
}
