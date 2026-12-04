import { readFileSync } from "node:fs";
import postcss from "postcss";
import { describe, expect, it } from "vitest";

const css = postcss.parse(
  readFileSync("src/components/layout/workspace.css", "utf8"),
);
function value(selector: string, property: string) {
  let result: string | undefined;
  css.walkRules(selector, (rule) => {
    rule.walkDecls(property, (declaration) => {
      result = declaration.value;
    });
  });
  return result;
}

describe("workspace titlebar spacing", () => {
  it("uses compact brand spacing below the Windows native titlebar", () => {
    expect(value(".vary-workspace", "--workspace-brand-top")).toBe("24px");
    expect(value(".vary-workspace", "--workspace-page-top")).toBe("24px");
  });

  it("preserves the macOS drag strip and existing content offsets", () => {
    expect(value(".workspace-drag-region", "height")).toBe("24px");
    expect(value(".workspace-drag-region + div", "--workspace-brand-top")).toBe(
      "24px",
    );
    expect(value(".workspace-drag-region + div", "--workspace-page-top")).toBe(
      "0px",
    );
  });
});

it("keeps Agent status text from pushing its action to the far edge", () => {
  const directory = postcss.parse(
    readFileSync("src/components/agents/agent-directory.css", "utf8"),
  );
  const declarations = new Map<string, string>();
  directory.walkRules(".agent-list-row .mp-agent-status-text", (rule) => {
    rule.walkDecls((declaration) => {
      declarations.set(declaration.prop, declaration.value);
    });
  });
  expect(declarations.get("flex")).toBe("0 1 auto");
  expect(declarations.get("white-space")).toBe("normal");
});

it("contains absolute screen-reader labels in each history scroll pane", () => {
  const history = postcss.parse(
    readFileSync("src/components/sessions/native-history.css", "utf8"),
  );
  const positioned = new Set<string>();
  history.walkRules((rule) => {
    rule.walkDecls("position", ({ value }) => {
      if (value === "relative") {
        rule.selectors.forEach((selector) => positioned.add(selector));
      }
    });
  });
  for (const pane of [
    ".history-projects",
    ".history-list",
    ".history-detail",
  ]) {
    expect(positioned.has(pane)).toBe(true);
  }
});
