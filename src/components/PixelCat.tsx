import { useEffect, useState, type Ref } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import faces from "@/assets/icons/pixel-cat.json";
import "./pixel-cat.css";

type Expression = keyof typeof faces | "working";

function isExpression(value: unknown): value is Expression {
  return (
    typeof value === "string" &&
    (value === "working" || Object.hasOwn(faces, value))
  );
}

function useExpression() {
  const [expression, setExpression] = useState<Expression>("normal");
  useEffect(() => {
    let disposed = false;
    let received = false;
    let unsubscribe: UnlistenFn | undefined;
    async function subscribe() {
      const off = await listen<unknown>("pixel-cat-state", ({ payload }) => {
        if (!disposed && isExpression(payload)) {
          received = true;
          setExpression(payload);
        }
      });
      if (disposed) return off();
      unsubscribe = off;
      if (isTauri()) {
        const initial = await invoke<unknown>("pixel_cat_state");
        if (!disposed && !received && isExpression(initial))
          setExpression(initial);
      }
    }
    void subscribe().catch(() => {
      // Standalone renderer previews have no desktop event bridge.
    });
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, []);
  return expression;
}

// The five rows start six units below the ears on the 17 x 13 brand grid.
const paths = Object.fromEntries(
  Object.entries(faces).map(([name, rows]) => [
    name,
    rows
      .map((row, y) =>
        Array.from(
          row.matchAll(/#+/g),
          (run) => `M${run.index} ${y + 6}h${run[0].length}v1H${run.index}Z`,
        ).join(""),
      )
      .join(""),
  ]),
);

export function PixelCat({
  eyes,
  replay = false,
}: {
  eyes?: Ref<SVGGElement>;
  replay?: boolean;
}) {
  const current = useExpression();
  return <CatMark eyes={eyes} expression={replay ? "normal" : current} />;
}

export function CatMark({
  eyes,
  expression = "normal",
}: {
  eyes?: Ref<SVGGElement>;
  expression?: Expression;
}) {
  return (
    <svg
      className="rt-cat"
      data-expression={expression}
      viewBox="0 0 17 13"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      <path
        fill="currentColor"
        d="M1 0h2v1h1v1h1v1h1v1h5V3h1V2h1V1h1V0h2v4h1v8h-1v1H1v-1H0V4h1Z"
      />
      <g className="rt-cat-eyes" ref={eyes} key={expression}>
        <path d={paths[expression === "working" ? "normal" : expression]} />
      </g>
    </svg>
  );
}
