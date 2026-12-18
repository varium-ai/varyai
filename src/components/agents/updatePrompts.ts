// Whether update entry points are surfaced in the UI: the workspace footer
// popover, proactive availability banners and per-Agent update buttons.
// Temporarily disabled in the product UI;
// tests opt in through `updatePromptState` to drive the update flows through
// their regular entry points.
export const updatePromptState = { visible: false };
