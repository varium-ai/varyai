import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  agentManifestsApi,
  type AgentManifest,
} from "@/lib/api/agentManifests";
import {
  applyAgentManifests,
  getAgentCapabilitySets,
} from "@/config/appConfig";

export const AGENT_MANIFESTS_QUERY_KEY = ["agent-manifests"] as const;

export function useAgentManifests(enabled = true) {
  return useQuery<AgentManifest[]>({
    queryKey: AGENT_MANIFESTS_QUERY_KEY,
    queryFn: async () => {
      const manifests = await agentManifestsApi.list();
      if (Array.isArray(manifests) && manifests.length > 0) {
        applyAgentManifests(manifests);
        return manifests;
      }
      return [];
    },
    enabled,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
}

export function useAgentCapabilitySets(enabled = true) {
  const query = useAgentManifests(enabled);
  const sets = useMemo(() => getAgentCapabilitySets(query.data), [query.data]);
  return {
    ...sets,
    manifests: query.data ?? [],
    isLoaded: Boolean(query.data && query.data.length > 0),
  };
}
