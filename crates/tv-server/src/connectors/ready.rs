//! Connectors that an administrator can add without looking for an address.
//!
//! Only services whose own documentation gives the address of a server that
//! they run, read on 19 December 2026. Each entry names that page.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Ready {
    pub name: &'static str,
    /// `{host}` is to be replaced by the host of the company.
    pub url: &'static str,
    pub documentation: &'static str,
}

pub const READY: &[Ready] = &[
    Ready {
        name: "Atlassian",
        url: "https://mcp.atlassian.com/v2/mcp",
        documentation: "https://support.atlassian.com/atlassian-ai-gateway/docs/get-started-with-the-atlassian-remote-mcp-server/",
    },
    Ready {
        name: "Cloudflare",
        url: "https://mcp.cloudflare.com/mcp",
        documentation: "https://developers.cloudflare.com/agents/model-context-protocol/cloudflare/servers-for-cloudflare/",
    },
    Ready {
        name: "GitLab",
        url: "https://{host}/api/v4/mcp",
        documentation: "https://docs.gitlab.com/user/model_context_protocol/mcp_server/",
    },
    Ready {
        name: "Linear",
        url: "https://mcp.linear.app/mcp",
        documentation: "https://linear.app/docs/mcp",
    },
    Ready {
        name: "Notion",
        url: "https://mcp.notion.com/mcp",
        documentation: "https://developers.notion.com/guides/mcp/get-started-with-mcp",
    },
    Ready {
        name: "Sentry",
        url: "https://mcp.sentry.dev/mcp",
        documentation: "https://mcp.sentry.dev/",
    },
];
