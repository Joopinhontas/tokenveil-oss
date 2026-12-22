# Single sign-on

TokenVeil speaks OpenID Connect, with any standard provider: Entra ID, Google, Okta, Keycloak and others. SAML is not supported.

It needs [HTTPS](https.md) and the address typed by the employees:

```yaml
    environment:
      TOKENVEIL_PUBLIC_URL: https://ai.example.com
```

## At your identity provider

Create an application of type "web", with this redirect address:

```
https://ai.example.com/api/auth/oidc/callback
```

Note three values: issuer, client id and client secret.

| Provider | Issuer |
|---|---|
| Entra ID | `https://login.microsoftonline.com/<tenant id>/v2.0` |
| Google | `https://accounts.google.com` |
| Okta | `https://<organisation>.okta.com` |
| Keycloak | `https://<host>/realms/<realm>` |

Restrict the application to the people who may use TokenVeil: whoever can open it gets an account at the first sign-in. With Google, choose the "Internal" user type.

## In TokenVeil

Third step of the installation wizard, or **Administration, Directory and SSO** later: enter the three values, test, save. The sign-in page then shows the button.

To give the administrator role from your directory, enter the name of a group in **Administrators group**, and have your provider put groups in the token. Entra ID sends the identifier of the group, not its name.

## When somebody leaves

OpenID Connect does not tell that an account was closed. TokenVeil therefore bounds what a sign-in gives:

| Setting | JSON field | Default | Meaning |
|---|---|---|---|
| Sign in again after | `session_hours` | 12 | Life of a session. The provider usually signs the person in again without a question |
| API keys suspended without a sign-in for | `key_days` | 7 | The keys work again after the next sign-in |

The services connected by the person are disconnected after 30 days without a sign-in, or `key_days` when it is longer.

To close sessions at once, declare this address at the provider as **back-channel logout** (Keycloak and Okta offer it, Entra ID and Google do not):

```
https://ai.example.com/api/auth/oidc/logout
```

The provider must be able to reach it. A logout closes the sessions and their streams, not the API keys: people log out every evening. To end everything at once, delete the account in **Administration, Users**. Give away its shared projects first: see [Take over the project of somebody who left](../projects.md#take-over-the-project-of-somebody-who-left).

## Without a click

For an automated deployment, put the same settings in a JSON document, and name the file with `TOKENVEIL_OIDC_FILE`. An unknown field stops the start.

```json
{
  "issuer": "https://sso.example.com/realms/company",
  "client_id": "tokenveil",
  "client_secret": "...",
  "user_group": "ai-users",
  "admin_group": "ai-admins"
}
```

Keep the local administrator account: it is the way back in when the identity provider does not answer.
