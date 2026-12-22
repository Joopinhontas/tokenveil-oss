/** Each family has its own hatching, so a token can be told apart without its colour. */
export type Family = "identity" | "contact" | "network" | "finance" | "secret" | "custom";

const BY_TYPE: Record<string, Family> = {
  PERSON: "identity",
  ORGANIZATION: "identity",
  LOCATION: "identity",
  CUSTOMER_REF: "identity",
  LICENSE_PLATE: "identity",
  SYSTEM_USER: "identity",
  LOG_IDENTITY: "identity",
  FR_NIR: "identity",
  US_SSN: "identity",
  NATIONAL_ID: "identity",
  DATE_OF_BIRTH: "identity",
  COMPANY_ID: "identity",
  EMAIL_ADDRESS: "contact",
  PHONE_NUMBER: "contact",
  IP_ADDRESS: "network",
  IP_INTERNAL: "network",
  MAC_ADDRESS: "network",
  HOSTNAME: "network",
  IBAN_CODE: "finance",
  BANK_ACCOUNT: "finance",
  CREDIT_CARD: "finance",
  TRANSACTION_AMOUNT: "finance",
  API_SECRET: "secret",
  PASSWORD: "secret",
  COMMON_PASSWORD: "secret",
  PRIVATE_KEY: "secret",
};

export function familyOf(type: string): Family {
  if (type.startsWith("AMOUNT_")) return "finance";
  return BY_TYPE[type] ?? "custom";
}
