import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AgentRewardsPanel } from "@/components/AgentRewardsPanel";
import {
  agentRewardsApi,
  type AgentRewardStatus,
} from "@/lib/api/agent-rewards";
import { settingsApi } from "@/lib/api/settings";

vi.mock("@/lib/api/agent-rewards", () => ({
  agentRewardsApi: {
    status: vi.fn(),
    claim: vi.fn(),
    setAuto: vi.fn(),
    startLogin: vi.fn(),
    pollLogin: vi.fn(),
    cancelLogin: vi.fn(),
    forget: vi.fn(),
    nativeAccount: vi.fn(),
  },
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock("@/lib/api/settings", () => ({
  settingsApi: { openExternal: vi.fn() },
}));
const initial: AgentRewardStatus = {
  app: "qoder",
  accountId: "a".repeat(64),
  label: "Synthetic account",
  autoEnabled: false,
  outcome: "not_checked",
  credit: 100,
  checkedAt: null,
  nextCheckAt: null,
};
function mount(app: "qoder" | "trae" | "zcode" = "qoder") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <AgentRewardsPanel app={app} />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.title" }));
  fireEvent.click(screen.getByRole("button", { name: "dailyCheckin.manage" }));
  return client;
}
beforeEach(() => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue(initial);
  vi.mocked(agentRewardsApi.claim).mockResolvedValue({
    ...initial,
    outcome: "claimed",
  });
  vi.mocked(agentRewardsApi.setAuto).mockResolvedValue({
    ...initial,
    autoEnabled: true,
  });
});
afterEach(() => vi.useRealTimers());
it("keeps the saved completion visible alongside a disconnected client warning", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    app: "trae",
    accountId: null,
    label: null,
    outcome: "connection_required",
    savedOutcome: "claimed",
    checkedAt: Date.UTC(2026, 10, 10),
  });
  mount("trae");
  await screen.findByText("agentRewards.outcomes.claimed");
  expect(
    screen.getByText(/agentRewards.outcomes.connection_required/),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("button", {
      name: /^dailyCheckin\.(todayReward|todayChecked|claimedReward|claimed)$/,
    }),
  ).toBeDisabled();
  expect(screen.getByRole("switch")).toBeDisabled();
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
});

it("does not prompt a ZCode user to sign in when the native account is protected", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    app: "zcode",
    accountId: null,
    label: null,
    outcome: "credentials_protected",
  });
  mount("zcode");
  await screen.findByText("agentRewards.zcodeProtectedHint");
  expect(
    screen.queryByText("agentRewards.outcomes.sign_in_required"),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "agentRewards.claim" }),
  ).toBeDisabled();
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
});

it("refreshes without claiming and passes the current account identity to an explicit claim", async () => {
  mount();
  await screen.findByText("Synthetic account");
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.refresh" }));
  await waitFor(() => expect(agentRewardsApi.status).toHaveBeenCalledTimes(2));
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.claim" }));
  await screen.findByText("agentRewards.outcomes.claimed");
  expect(agentRewardsApi.claim).toHaveBeenCalledExactlyOnceWith(
    "qoder",
    initial.accountId,
  );
  expect(
    screen.getByRole("button", {
      name: /^dailyCheckin\.(todayReward|todayChecked|claimedReward|claimed)$/,
    }),
  ).toBeDisabled();
});
it.each(["inactive", "ineligible", "connection_required"] as const)(
  "does not offer a claim for %s",
  async (outcome) => {
    vi.mocked(agentRewardsApi.status).mockResolvedValue({
      ...initial,
      outcome,
    });
    mount("zcode");
    await screen.findByText(`agentRewards.outcomes.${outcome}`);
    expect(
      screen.getByRole("button", { name: "agentRewards.claim" }),
    ).toBeDisabled();
    expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  },
);
it("requires verification in ZCode's official client before claiming", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    app: "zcode",
    outcome: "own_app_required",
  });
  mount("zcode");
  await screen.findByText("agentRewards.zcodeVerificationHint");
  const claim = screen.getByRole("button", {
    name: "agentRewards.verificationRequired",
  });
  expect(claim).toBeDisabled();
  fireEvent.click(claim);
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
});
it("enables automation only for the currently displayed account", async () => {
  mount("trae");
  await screen.findByText("Synthetic account");
  fireEvent.click(
    screen.getByRole("switch", { name: "agentRewards.autoLabel" }),
  );
  await waitFor(() =>
    expect(agentRewardsApi.setAuto).toHaveBeenCalledExactlyOnceWith(
      "trae",
      initial.accountId,
      true,
    ),
  );
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
});
it.each(["qoder", "trae", "zcode"] as const)(
  "keeps the observed %s reward when saving an account preference",
  async (app) => {
    const observed = { ...initial, app, outcome: "already_checked" as const };
    vi.mocked(agentRewardsApi.status).mockResolvedValue(observed);
    vi.mocked(agentRewardsApi.setAuto).mockResolvedValue({
      ...initial,
      app,
      credit: null,
      autoEnabled: true,
      autoConfigured: true,
    });
    const client = mount(app);
    await screen.findByText("Synthetic account");
    const toggle = await screen.findByRole("switch", {
      name: "agentRewards.autoLabel",
    });
    fireEvent.click(toggle);
    await waitFor(() =>
      expect(client.getQueryData(["agentRewards", app])).toEqual({
        ...observed,
        autoEnabled: true,
        autoConfigured: true,
      }),
    );
    expect(toggle).toBeChecked();
  },
);
it("authorizes Qoder independently without claiming or enabling automation", async () => {
  vi.mocked(agentRewardsApi.startLogin).mockResolvedValue({
    loginId: "synthetic-login",
    url: "https://qoder.cn/device/selectAccounts",
  });
  vi.mocked(agentRewardsApi.pollLogin).mockResolvedValue({ complete: true });
  mount();
  await screen.findByText("Synthetic account");
  fireEvent.click(
    screen.getByRole("button", { name: "agentRewards.authorize" }),
  );
  await waitFor(() =>
    expect(settingsApi.openExternal).toHaveBeenCalledWith(
      "https://qoder.cn/device/selectAccounts",
    ),
  );
  await waitFor(() => expect(agentRewardsApi.status).toHaveBeenCalledTimes(2));
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
});
it("cancels the pending grant when opening the browser fails and hides private errors", async () => {
  vi.mocked(agentRewardsApi.startLogin).mockResolvedValue({
    loginId: "synthetic-login",
    url: "https://qoder.cn/device/selectAccounts",
  });
  vi.mocked(settingsApi.openExternal).mockRejectedValueOnce(
    new Error("synthetic-private-detail"),
  );
  mount();
  await screen.findByText("Synthetic account");
  fireEvent.click(
    screen.getByRole("button", { name: "agentRewards.authorize" }),
  );
  await screen.findByText("agentRewards.operationFailed");
  expect(agentRewardsApi.cancelLogin).toHaveBeenCalledWith(
    "qoder",
    "synthetic-login",
  );
  expect(
    screen.queryByText(/synthetic-private-detail/),
  ).not.toBeInTheDocument();
});

it("reads the native Qoder login without opening a browser or enabling automatic claims", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    source: "browser",
    nativeAvailable: true,
  });
  vi.mocked(agentRewardsApi.nativeAccount).mockResolvedValue({
    ...initial,
    source: "native",
    label: "Native Qoder account",
  });
  mount();
  await screen.findByText("Synthetic account");
  fireEvent.click(
    screen.getByRole("button", { name: "agentRewards.readNative" }),
  );
  await screen.findByText("Native Qoder account");
  expect(agentRewardsApi.nativeAccount).toHaveBeenCalledOnce();
  expect(agentRewardsApi.startLogin).not.toHaveBeenCalled();
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
  expect(screen.getByText("agentRewards.sources.native")).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "agentRewards.forget" }),
  ).not.toBeInTheDocument();
});

it("removes the backup grant independently of the current native account", async () => {
  const backup = "b".repeat(64);
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    source: "native",
    nativeAvailable: true,
    browserAccountId: backup,
  });
  mount();
  await screen.findByText("Synthetic account");
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.forget" }));
  await waitFor(() =>
    expect(agentRewardsApi.forget).toHaveBeenCalledWith("qoder", backup),
  );
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
});

it("offers native access permission when the detected client has no readable account yet", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    source: "native",
    nativeAvailable: true,
    accountId: null,
    label: null,
    outcome: "credentials_protected",
  });
  vi.mocked(agentRewardsApi.nativeAccount).mockResolvedValue({
    ...initial,
    source: "native",
  });
  mount();
  const button = await screen.findByRole("button", {
    name: "agentRewards.readNative",
  });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  await screen.findByText("Synthetic account");
  expect(agentRewardsApi.nativeAccount).toHaveBeenCalledOnce();
  expect(agentRewardsApi.startLogin).not.toHaveBeenCalled();
  expect(agentRewardsApi.claim).not.toHaveBeenCalled();
});

it.each(
  (["qoder", "trae", "zcode"] as const).flatMap((app) =>
    (["claimed", "already_checked"] as const).map((outcome) => ({
      app,
      outcome,
    })),
  ),
)(
  "disables completed $app claims for $outcome until the next reward window",
  async ({ app, outcome }) => {
    vi.mocked(agentRewardsApi.status).mockResolvedValue({
      ...initial,
      app,
      outcome,
    });
    mount(app);
    const completed = await screen.findByRole("button", {
      name: /^dailyCheckin\.(todayReward|todayChecked|claimedReward|claimed)$/,
    });
    expect(completed).toBeDisabled();
    expect(completed).toHaveTextContent(
      app === "zcode"
        ? "dailyCheckin.claimedReward"
        : "dailyCheckin.todayReward",
    );
    if (app !== "qoder")
      expect(screen.getByText("dailyCheckin.noData")).toBeVisible();
    const days = screen.getAllByRole("listitem");
    expect(
      days.slice(0, 6).every((day) => day.dataset.state === "unknown"),
    ).toBe(true);
    expect(days[6]).toHaveAttribute(
      "data-state",
      app === "zcode" ? "complete" : "unknown",
    );
    if (app === "zcode") {
      expect(days[6]).toHaveTextContent("agentRewards.currentWindow");
      expect(days[6]).not.toHaveAttribute("data-date");
    }
    fireEvent.click(completed);
    expect(agentRewardsApi.claim).not.toHaveBeenCalled();
    vi.mocked(agentRewardsApi.status).mockResolvedValue({ ...initial, app });
    fireEvent.click(
      screen.getByRole("button", { name: "agentRewards.refresh" }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "agentRewards.claim" }),
      ).toBeEnabled(),
    );
    expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  },
);

it.each([
  { outcome: "already_checked", window: "current", complete: true },
  { outcome: "connection_required", window: "current", complete: true },
  { outcome: "not_checked", window: "current", complete: false },
  { outcome: "already_checked", window: "expired", complete: false },
  { outcome: "already_checked", window: "missing", complete: false },
  { outcome: "already_checked", window: "future", complete: false },
] as const)(
  "shows only the current TRAE CN date for $outcome with a $window window",
  async ({ outcome, window, complete }) => {
    vi.setSystemTime(new Date("2026-11-26T17:00:00Z"));
    const nextCheckAt = {
      current: Date.UTC(2026, 10, 27, 16),
      expired: Date.UTC(2026, 10, 26, 16),
      missing: null,
      future: Date.UTC(2026, 10, 28, 16),
    }[window];
    const saved = outcome === "connection_required";
    vi.mocked(agentRewardsApi.status).mockResolvedValue({
      ...initial,
      app: "trae",
      accountId: saved ? null : initial.accountId,
      outcome,
      savedOutcome: saved ? "claimed" : null,
      checkedAt: Date.UTC(2026, 10, 26, 17),
      nextCheckAt,
    });
    mount("trae");
    await screen.findByText(
      `agentRewards.outcomes.${saved ? "claimed" : outcome}`,
    );
    const days = screen.getAllByRole("listitem");
    expect(
      days.slice(0, 6).every((day) => day.dataset.state === "unknown"),
    ).toBe(true);
    expect(days[6]).toHaveAttribute("aria-current", "date");
    expect(days[6]).toHaveAttribute("data-date", "2026-11-27");
    expect(days[6]).toHaveAttribute(
      "data-state",
      complete ? "complete" : "unknown",
    );
    expect(agentRewardsApi.claim).not.toHaveBeenCalled();
  },
);

it("marks the TRAE CN date on claim and clears it when the active account changes", async () => {
  vi.setSystemTime(new Date("2026-11-26T17:00:00Z"));
  const status: AgentRewardStatus = {
    ...initial,
    app: "trae",
    nextCheckAt: Date.UTC(2026, 10, 27, 16),
  };
  vi.mocked(agentRewardsApi.status).mockResolvedValue(status);
  vi.mocked(agentRewardsApi.claim).mockResolvedValue({
    ...status,
    outcome: "claimed",
  });
  mount("trae");
  const claim = await screen.findByRole("button", {
    name: "agentRewards.claim",
  });
  await waitFor(() => expect(claim).toBeEnabled());
  fireEvent.click(claim);
  await waitFor(() =>
    expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
      "data-state",
      "complete",
    ),
  );
  expect(agentRewardsApi.status).toHaveBeenCalledOnce();

  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...status,
    accountId: "b".repeat(64),
  });
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.refresh" }));
  await waitFor(() =>
    expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
      "data-state",
      "unknown",
    ),
  );
});

it.each(["zcode", "trae"] as const)(
  "shows the current %s account picker and explains native account management",
  async (app) => {
    vi.mocked(agentRewardsApi.status).mockResolvedValue({ ...initial, app });
    mount(app);
    await screen.findByText("Synthetic account");
    expect(
      screen.getByRole("combobox", { name: "agentRewards.account" }),
    ).toBeEnabled();
    expect(
      screen.getByText("agentRewards.nativeAccountManagement"),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "agentRewards.authorize" }),
    ).not.toBeInTheDocument();
  },
);

it.each(["browser", "native"] as const)(
  "refresh reads the detected %s native login only on explicit interaction",
  async (source) => {
    vi.mocked(agentRewardsApi.status).mockResolvedValue({
      ...initial,
      source,
      nativeAvailable: true,
      accountId: null,
      label: null,
      outcome: "credentials_protected",
    });
    vi.mocked(agentRewardsApi.nativeAccount).mockResolvedValue({
      ...initial,
      source: "native",
      nativeAvailable: true,
    });
    mount();
    await screen.findByText("agentRewards.nativeAccessHint");
    expect(agentRewardsApi.nativeAccount).not.toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: "agentRewards.refresh" }),
    );
    await screen.findByText("Synthetic account");
    expect(agentRewardsApi.nativeAccount).toHaveBeenCalledOnce();
    expect(agentRewardsApi.claim).not.toHaveBeenCalled();
    expect(agentRewardsApi.startLogin).not.toHaveBeenCalled();
    expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: "agentRewards.refresh" }),
    );
    await waitFor(() =>
      expect(agentRewardsApi.status).toHaveBeenCalledTimes(2),
    );
    expect(agentRewardsApi.nativeAccount).toHaveBeenCalledOnce();
  },
);

it("shows only account-scoped confirmed Qoder dates and does not backfill from checkedAt", async () => {
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    rewardDay: "2026-11-16",
    confirmedDates: ["2026-11-14", "2026-11-16"],
    checkedAt: Date.UTC(2026, 10, 15),
    outcome: "already_checked",
  });
  mount();
  await screen.findByText("Synthetic account");
  const days = screen.getAllByRole("listitem");
  expect(days.map((day) => day.dataset.date)).toEqual([
    "2026-11-10",
    "2026-11-11",
    "2026-11-12",
    "2026-11-13",
    "2026-11-14",
    "2026-11-15",
    "2026-11-16",
  ]);
  expect(days.map((day) => day.dataset.state)).toEqual([
    "unknown",
    "unknown",
    "unknown",
    "unknown",
    "complete",
    "unknown",
    "complete",
  ]);
  expect(screen.queryByText("dailyCheckin.streak")).not.toBeInTheDocument();
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    accountId: "b".repeat(64),
    rewardDay: "2026-11-16",
    confirmedDates: [],
  });
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.refresh" }));
  await waitFor(() =>
    expect(
      screen
        .getAllByRole("listitem")
        .every((day) => day.dataset.state === "unknown"),
    ).toBe(true),
  );
});

it.each(["native", "browser"] as const)(
  "updates the current Qoder dot immediately after a %s claim without refreshing",
  async (source) => {
    const status: AgentRewardStatus = {
      ...initial,
      source,
      rewardDay: "2026-11-17",
      confirmedDates: ["2026-11-16"],
    };
    vi.mocked(agentRewardsApi.status).mockResolvedValue(status);
    vi.mocked(agentRewardsApi.claim).mockResolvedValue({
      ...status,
      outcome: "claimed",
      confirmedDates: ["2026-11-16", "2026-11-17"],
    });
    mount();
    await screen.findByText("Synthetic account");
    expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
      "data-state",
      "unknown",
    );
    fireEvent.click(screen.getByRole("button", { name: "agentRewards.claim" }));
    await waitFor(() =>
      expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
        "data-state",
        "complete",
      ),
    );
    expect(screen.getAllByRole("listitem")[5]).toHaveAttribute(
      "data-state",
      "complete",
    );
    expect(agentRewardsApi.status).toHaveBeenCalledOnce();
    expect(agentRewardsApi.setAuto).not.toHaveBeenCalled();
  },
);

it("keeps the confirmed Qoder dot when an older refresh finishes after a claim", async () => {
  const status = { ...initial, rewardDay: "2026-11-17", confirmedDates: [] };
  const claimed = {
    ...status,
    outcome: "claimed" as const,
    confirmedDates: ["2026-11-17"],
  };
  let finishClaim!: (value: AgentRewardStatus) => void;
  let finishRefresh!: (value: AgentRewardStatus) => void;
  vi.mocked(agentRewardsApi.status)
    .mockResolvedValueOnce(status)
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishRefresh = resolve;
        }),
    );
  vi.mocked(agentRewardsApi.claim).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finishClaim = resolve;
      }),
  );
  const client = mount();
  const claim = await screen.findByRole("button", {
    name: "agentRewards.claim",
  });
  await waitFor(() => expect(claim).toBeEnabled());
  fireEvent.click(claim);
  await waitFor(() => expect(finishClaim).toBeTypeOf("function"));
  const refresh = client.invalidateQueries({
    queryKey: ["agentRewards", "qoder"],
  });
  await waitFor(() => expect(finishRefresh).toBeTypeOf("function"));
  finishClaim(claimed);
  await waitFor(() =>
    expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
      "data-state",
      "complete",
    ),
  );
  await act(async () => {
    finishRefresh(status);
    await refresh;
  });
  expect(client.getQueryData(["agentRewards", "qoder"])).toEqual(claimed);
  expect(screen.getAllByRole("listitem")[6]).toHaveAttribute(
    "data-state",
    "complete",
  );
});

it("shows progress while saving the automatic check-in preference and restores it on failure", async () => {
  let fail!: (reason: Error) => void;
  vi.mocked(agentRewardsApi.setAuto).mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject;
      }),
  );
  mount("trae");
  const toggle = await screen.findByRole("switch", {
    name: "agentRewards.autoLabel",
  });
  await waitFor(() => expect(toggle).toBeEnabled());
  fireEvent.click(toggle);
  await screen.findByText("common.saving");
  expect(toggle).toBeChecked();
  expect(toggle).toBeDisabled();
  fail(new Error("synthetic-private-detail"));
  await waitFor(() => expect(toggle).toBeEnabled());
  expect(toggle).not.toBeChecked();
  expect(screen.queryByText("common.saving")).toBeNull();
});

it("saves Qoder automatic check-in during a slow reward refresh", async () => {
  mount();
  const toggle = await screen.findByRole("switch", {
    name: "agentRewards.autoLabel",
  });
  await waitFor(() => expect(toggle).toBeEnabled());
  vi.mocked(agentRewardsApi.status).mockImplementationOnce(
    () => new Promise(() => {}),
  );
  fireEvent.click(screen.getByRole("button", { name: "agentRewards.refresh" }));
  await waitFor(() => expect(agentRewardsApi.status).toHaveBeenCalledTimes(2));
  expect(toggle).toBeEnabled();
  fireEvent.click(toggle);
  await waitFor(() => expect(toggle).toBeChecked());
  await waitFor(() => expect(toggle).toBeEnabled());
  expect(agentRewardsApi.setAuto).toHaveBeenCalledWith(
    "qoder",
    initial.accountId,
    true,
  );
});

it("keeps yesterday's confirmed TRAE date after the UTC+8 month changes", async () => {
  vi.setSystemTime(new Date("2026-11-30T17:00:00Z"));
  vi.mocked(agentRewardsApi.status).mockResolvedValue({
    ...initial,
    app: "trae",
    outcome: "not_checked",
    confirmedDates: ["2026-11-30"],
  });
  mount("trae");
  await waitFor(() => {
    const dates = screen.getAllByRole("listitem");
    expect(dates[5]).toHaveAttribute("data-date", "2026-11-30");
    expect(dates[5]).toHaveAttribute("data-state", "complete");
    expect(dates[6]).toHaveAttribute("data-state", "unknown");
  });
});
