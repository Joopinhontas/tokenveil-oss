import { ApiError } from "../api/client";
import { connectors } from "../api/endpoints";

/** Goes to the sign-in page of a service, which then sends the person back here. */
export async function signIn(connector: number): Promise<void> {
  const { url } = await connectors.connect(connector);
  // The address comes from that service.
  if (!/^https?:$/.test(new URL(url).protocol)) throw new ApiError("", 502, null, "connector_unexpected");
  location.assign(url);
}
