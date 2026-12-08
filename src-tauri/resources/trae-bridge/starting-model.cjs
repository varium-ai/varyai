"use strict";
// Self-contained: executed in each user-launched native chat window.
function createStartingModelAdapter(req) {
  let applied;
  // The China Agent window packages these services separately from the IDE.
  const modules = req?.m?.[714284]
    ? {
        container: 714284,
        ports: 908594,
        models: 658660,
        labels: 587327,
        agents: 273916,
      }
    : {
        container: 14284,
        ports: 8594,
        models: 58660,
        labels: 87327,
        agents: 73916,
      };
  const selectionPort = () =>
    req(modules.ports).XT.tryResolve(Symbol.for("ModelSelectPort"));
  const scopeOf = (port) => port?.getSelectionStorageIdentity?.();
  function legacyAgentType(type) {
    if (!req.m) return req(46623).KP(type);
    const ids = Object.keys(req.m).filter((id) => {
      const source = Function.prototype.toString.call(req.m[id]);
      return (
        /\bKP\s*:/.test(source) &&
        source.includes('"dev_agent"') &&
        source.includes('"builder_with_mcp"')
      );
    });
    if (ids.length !== 1) throw Error("starting_model_unavailable");
    return req(ids[0]).KP(type);
  }
  return {
    needsSelection(nativeId) {
      return (
        applied?.nativeId !== nativeId ||
        applied?.scope !== scopeOf(selectionPort())
      );
    },
    async select(nativeId) {
      try {
        const di = req(modules.container).$t.getInstance();
        if (!di.isInitialized()) throw Error();
        const store = di.resolve(Symbol.for("ModelStore")),
          domain = di.resolve(Symbol.for("ModelDomainService")),
          persistence = di.resolve(Symbol.for("ModelPersistenceService")),
          app = di.resolve(Symbol.for("ModelAppService")),
          port = selectionPort(),
          scope = scopeOf(port),
          host = port?.modelHostService,
          models = req(modules.models),
          labelFor = req(modules.labels).qR,
          targets = new Map();
        // The native host restores recent selections separately from loading models.
        if (
          (await host?.ensureModelsLoaded?.()) === false ||
          host?.isModelSelectionReady?.() === false
        )
          throw Error();
        const policy = port?.getHostContext?.()?.modelSelectionPolicy;
        // Enumerate native Agent types; only modes exposing this exact custom model participate.
        for (const type of new Set(Object.values(req(modules.agents).Eo))) {
          const effectiveType =
            policy?.strategy === "ai-chat"
              ? (policy.agentTypeAliases?.[type] ?? type)
              : type;
          const forcedMode = policy?.forcedModeByAgentType?.[effectiveType];
          if (
            forcedMode !== undefined &&
            forcedMode !== models.VY.Manual &&
            forcedMode !== models.VY.Max
          )
            continue;
          const label = labelFor(type, policy);
          if (targets.has(label)) continue;
          const candidates = store.modelsByAgentType
            .get(type, policy)
            .filter((row) => row.custom_model_id === nativeId);
          if (!candidates.length) continue;
          if (
            candidates.length !== 1 ||
            !models.UU(candidates[0]) ||
            port?.isModelSelectionRestricted?.(candidates[0])
          )
            throw Error();
          targets.set(label, {
            type,
            modelId: models.NR(candidates[0], label),
          });
        }
        if (!targets.size) throw Error();
        let success = true;
        for (const [label, { type, modelId }] of targets) {
          if (scope !== scopeOf(port)) throw Error();
          try {
            const selection = { modelId, mode: models.VY.Manual };
            // No session ID: preserve explicit selections in existing conversations.
            if (
              port?.persistUserModelSelection &&
              (await port.persistUserModelSelection({
                agentType: type,
                selection,
              })) === false
            )
              throw Error();
            domain.setNewSessionSelection?.(label, undefined);
            domain.setRecentUserSelection(label, selection);
            await persistence.saveRecentUserSelection(
              domain.getRecentUserSelectionMap(),
            );
            app.notifyHostModelSelectionChange({
              agentType: type,
              modelId,
              mode: models.VY.Manual,
              modelChanged: true,
              modeChanged: true,
            });
            const actual = domain.getUserSelectedModel(undefined, type, policy);
            if (actual?.modelId !== modelId || actual?.mode !== models.VY.Manual)
              throw Error();
            const legacy = port?.legacyModelSelectionAdapter;
            if (legacy) {
              const legacyType = legacyAgentType(type),
                relation = legacy.sessionRelationStore;
              await relation.persistGlobalModelMap();
              await relation.persistGlobalModeMap();
              if (
                legacy.getSelectedModel(undefined, legacyType)
                  ?.custom_model_id !== nativeId ||
                legacy.getSelectedMode(undefined, legacyType) !== models.VY.Manual
              )
                throw Error();
            }
          } catch {
            success = false;
          }
        }
        if (!success || scope !== scopeOf(port)) throw Error();
        applied = { nativeId, scope };
        return true;
      } catch {
        throw Error("starting_model_unavailable");
      }
    },
  };
}
module.exports = { createStartingModelAdapter };
