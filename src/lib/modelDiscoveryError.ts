const discoveryReasons: Record<string, string> = {
  modelDiscoveryNetwork: "network",
  modelDiscoveryTimeout: "timeout",
  modelDiscoveryAuthentication: "authentication",
  modelDiscoveryForbidden: "forbidden",
  modelDiscoveryRateLimited: "rateLimited",
  modelDiscoveryUnavailable: "unavailable",
  modelDiscoveryInvalidResponse: "invalidResponse",
  emptyCatalog: "empty",
};

export function modelDiscoveryErrorKey(cause: unknown): string | undefined {
  if (typeof cause !== "string" || !cause.startsWith("routingUpstreams."))
    return undefined;
  const code = cause.slice("routingUpstreams.".length);
  const reason = Object.hasOwn(discoveryReasons, code)
    ? discoveryReasons[code]
    : undefined;
  return reason ? `modelDiscovery.${reason}` : undefined;
}
