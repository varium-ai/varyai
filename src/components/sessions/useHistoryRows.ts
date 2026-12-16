import { useState } from "react";
import { useQueries } from "@tanstack/react-query";
import {
  nativeHistoryApi,
  type HistoryAccess,
  type HistoryAgent,
  type HistoryRow,
  type HistorySearch,
} from "@/lib/api/sessions";

export function useHistoryRows(
  stores: HistoryAccess[],
  search?: HistorySearch,
) {
  const searchKey = JSON.stringify(search ?? null);
  const granted = stores.filter((s) => s.granted);
  type Cursor = { agent: HistoryAgent; scope: string | null; offset: number };
  const [extra, setExtra] = useState<{ key: string; pages: Cursor[] }>({
    key: searchKey,
    pages: [],
  });
  const cursors = extra.key === searchKey ? extra.pages : [];
  const requests = granted.flatMap(({ agent, scope }) => [
    { agent, scope, offset: 0 },
    ...cursors.filter((p) => p.agent === agent && p.scope === scope),
  ]);
  const queries = useQueries({
    queries: requests.map(({ agent, scope, offset }) => ({
      queryKey: [
        "native-history",
        agent,
        scope,
        offset,
        ...(search ? [search] : []),
      ],
      queryFn: () =>
        search
          ? nativeHistoryApi.list(agent, offset, search)
          : nativeHistoryApi.list(agent, offset),
      retry: false,
      gcTime: 0,
    })),
  });
  return granted.map(({ agent, scope }) => {
    const pages = new Map(
      requests.flatMap((r, i) =>
        r.agent === agent ? [[r.offset, queries[i]] as const] : [],
      ),
    );
    const rows: HistoryRow[] = [];
    let next: number | null = 0;
    let partial = false;
    let pending = false;
    let loadingMore = false;
    let error: Error | null = null;
    // A refresh may change a cursor. Only its currently reachable pages belong in the list.
    while (next !== null) {
      const page = pages.get(next);
      if (!page) break;
      if (page.isError) {
        error = page.error;
        rows.length = 0;
        next = null;
        break;
      }
      if (!page.data) {
        pending = true;
        loadingMore = next > 0;
        next = null;
        break;
      }
      rows.push(...page.data.rows);
      partial ||= page.data.partial;
      if (page.data.next !== null && page.data.next <= next) {
        partial = true;
        next = null;
        break;
      }
      next = page.data.next;
    }
    const offset = next;
    return {
      agent,
      rows,
      partial,
      pending,
      loadingMore,
      error,
      next,
      loadMore() {
        if (offset !== null)
          setExtra((prev) => {
            const pages = prev.key === searchKey ? prev.pages : [];
            if (
              pages.some(
                (p) =>
                  p.agent === agent && p.scope === scope && p.offset === offset,
              )
            )
              return prev;
            return {
              key: searchKey,
              pages: [...pages, { agent, scope, offset }],
            };
          });
      },
    };
  });
}
