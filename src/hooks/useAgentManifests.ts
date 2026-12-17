import { useQuery } from "@tanstack/react-query";
import {
  agentManifestsApi,
  type AgentManifest,
} from "@/lib/api/agentManifests";

export const AGENT_MANIFESTS_QUERY_KEY = ["agent-manifests"] as const;

export function useAgentManifests(enabled = true) {
  return useQuery<AgentManifest[]>({
    queryKey: AGENT_MANIFESTS_QUERY_KEY,
    queryFn: () => agentManifestsApi.list(),
    enabled,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
}
