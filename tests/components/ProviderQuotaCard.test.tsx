import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ProviderQuotaCard } from "@/components/providers/ProviderQuotaCard";

const tier = {
  name: "Gemini 4 Argon · seven_day",
  utilization: 0,
  resetsAt: "2030-01-01T12:00:00Z",
};

it("names an unused window while retaining its full model and reset in the ring tooltip", () => {
  render(
    <ProviderQuotaCard
      name="Synthetic account"
      items={[{ tier, label: "Gemini 4 Argon 7d" }]}
      status={null}
      fetching={false}
      loading={false}
      refresh={vi.fn()}
      card={{ remaining: true, toggle: vi.fn() }}
    />,
  );
  expect(screen.getByText("quotaPanel.unused")).toBeVisible();
  expect(screen.getByText("Gemini 4")).toBeVisible();
  expect(
    screen.getByRole("meter", { name: "Gemini 4 Argon 7d" }),
  ).toHaveAttribute("aria-valuenow", "100");
  expect(
    screen.getByRole("button", { name: /Gemini 4 Argon 7d/ }),
  ).toHaveAttribute(
    "title",
    expect.stringContaining("Gemini 4 Argon 7d\ncodexProvider.resets"),
  );
});

it("keeps a stale status visible even when the last reading was unused", () => {
  render(
    <ProviderQuotaCard
      name="Synthetic account"
      items={[{ tier, label: "Gemini 4 Argon 7d" }]}
      status="codexProvider.quotaStale"
      fetching={false}
      loading={false}
      refresh={vi.fn()}
      card={{ remaining: true, toggle: vi.fn() }}
    />,
  );
  expect(screen.getByText("codexProvider.quotaStale")).toBeVisible();
  expect(screen.queryByText("quotaPanel.unused")).not.toBeInTheDocument();
});

it("marks 5-character fractional percentages compact inside the 44x44 dial", () => {
  render(
    <ProviderQuotaCard
      name="Synthetic account"
      items={[
        {
          tier: { name: "daily", utilization: 8.3, resetsAt: null },
          label: "1d",
        },
        {
          tier: { name: "weekly", utilization: 50, resetsAt: null },
          label: "7d",
        },
      ]}
      status={null}
      fetching={false}
      loading={false}
      refresh={vi.fn()}
      card={{ remaining: true, toggle: vi.fn() }}
    />,
  );

  const decimalMeter = screen.getByRole("meter", { name: "1d" });
  expect(decimalMeter).toHaveTextContent("91.7%");
  expect(decimalMeter).toHaveAttribute("data-compact", "true");
  expect(decimalMeter.querySelector("svg")).toHaveAttribute(
    "viewBox",
    "0 0 44 44",
  );

  const integerMeter = screen.getByRole("meter", { name: "7d" });
  expect(integerMeter).toHaveTextContent("50%");
  expect(integerMeter).not.toHaveAttribute("data-compact");
});
