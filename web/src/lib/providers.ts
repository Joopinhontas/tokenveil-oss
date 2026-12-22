import type { Account, ProviderId } from "./api/types";

/** How to connect each AI provider: the same description serves personal accounts and company contracts. */
export interface ProviderField {
  name: string;
  secret?: boolean;
  multiline?: boolean;
  placeholder?: string;
}

export interface PersonalProvider {
  id: ProviderId;
  name: string;
  fields: ProviderField[];
  linked: (account: Account) => boolean;
}

const API_KEY: ProviderField[] = [{ name: "api_key", secret: true }];
const VERTEX: ProviderField[] = [
  { name: "project_id" },
  { name: "region", placeholder: "europe-west1" },
  { name: "service_account_json", secret: true, multiline: true },
];
const BEDROCK: ProviderField[] = [
  { name: "aws_access_key" },
  { name: "aws_secret_key", secret: true },
  { name: "aws_region", placeholder: "eu-west-3" },
];
const AZURE: ProviderField[] = [
  { name: "endpoint", placeholder: "https://entreprise.openai.azure.com" },
  { name: "deployment" },
  { name: "api_key", secret: true },
];

export const PERSONAL: PersonalProvider[] = [
  {
    id: "claude",
    name: "Claude",
   
    fields: API_KEY,
    linked: (account) => account.linked,
  },
  { id: "azure", name: "Azure OpenAI", fields: AZURE, linked: (a) => a.azure_linked },
  { id: "openai", name: "OpenAI", fields: API_KEY, linked: (a) => a.openai_linked },
  { id: "gemini", name: "Gemini", fields: API_KEY, linked: (a) => a.gemini_linked },
  { id: "mistral", name: "Mistral AI", fields: API_KEY, linked: (a) => a.mistral_linked },
  { id: "bedrock", name: "Amazon Bedrock", fields: BEDROCK, linked: (a) => a.bedrock_linked },
  { id: "vertex", name: "Google Vertex AI", fields: VERTEX, linked: (a) => a.vertex_linked },
];

/** Contracts a company can connect. Names are in the dictionary: `contract.providers`. */
export const COMPANY: Record<string, ProviderField[]> = {
  anthropic: API_KEY,
  azure: AZURE,
  openai: API_KEY,
  gemini: API_KEY,
  mistral: API_KEY,
  bedrock: BEDROCK,
  vertex: VERTEX,
  compatible: [{ name: "base_url", placeholder: "http://ollama.interne:11434/v1" }, { name: "api_key", secret: true }],
};

/** Fields that may stay empty: a local model often has no key. */
export function isOptional(provider: string, field: string): boolean {
  return provider === "compatible" && field === "api_key";
}
