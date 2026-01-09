//! rmcp-printers: Cross-platform printer management MCP server
//!
//! Tools for listing printers, printing files/text, and managing print jobs.
//! Uses CUPS on Unix/Linux, Winspool on Windows.

use printers::{
    common::base::{
        job::PrinterJobOptions,
        printer::PrinterState,
    },
    get_default_printer, get_printer_by_name, get_printers,
};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters, ServerHandler},
    model::*,
    ErrorData as McpError,
    ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

// === Parameter Types ===

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EmptyParams {}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PrinterNameParams {
    /// Name of the printer
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PrintFileParams {
    /// Name of the printer (uses default if not specified)
    pub printer: Option<String>,
    /// Path to the file to print
    pub file_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PrintTextParams {
    /// Name of the printer (uses default if not specified)
    pub printer: Option<String>,
    /// Text content to print
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JobParams {
    /// Name of the printer
    pub printer: String,
    /// Job ID
    pub job_id: u64,
}

// === Response Types ===

#[derive(Debug, Serialize)]
struct PrinterInfo {
    name: String,
    system_name: String,
    driver_name: String,
    uri: String,
    is_default: bool,
    state: String,
}

fn state_to_string(state: &PrinterState) -> String {
    match state {
        PrinterState::READY => "ready".to_string(),
        PrinterState::OFFLINE => "offline".to_string(),
        PrinterState::PAUSED => "paused".to_string(),
        PrinterState::PRINTING => "printing".to_string(),
        PrinterState::UNKNOWN => "unknown".to_string(),
    }
}

// === Server ===

#[derive(Debug)]
pub struct PrintersServer {
    pub tool_router: ToolRouter<Self>,
}

impl Default for PrintersServer {
    fn default() -> Self {
        Self::new()
    }
}

impl PrintersServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

// Tool implementations
#[rmcp::tool_router]
impl PrintersServer {
    #[rmcp::tool(description = "List all available printers on the system")]
    pub async fn list_printers(
        &self,
        Parameters(_params): Parameters<EmptyParams>,
    ) -> Result<CallToolResult, McpError> {
        let printers = get_printers();

        let printer_list: Vec<PrinterInfo> = printers
            .iter()
            .map(|p| PrinterInfo {
                name: p.name.clone(),
                system_name: p.system_name.clone(),
                driver_name: p.driver_name.clone(),
                uri: p.uri.clone(),
                is_default: p.is_default,
                state: state_to_string(&p.state),
            })
            .collect();

        let output = if printer_list.is_empty() {
            "No printers found.".to_string()
        } else {
            let mut result = format!("Found {} printer(s):\n\n", printer_list.len());
            for printer in &printer_list {
                result.push_str(&format!(
                    "• {} {}\n  System: {}\n  Driver: {}\n  URI: {}\n  State: {}\n\n",
                    printer.name,
                    if printer.is_default { "(default)" } else { "" },
                    printer.system_name,
                    printer.driver_name,
                    printer.uri,
                    printer.state
                ));
            }
            result
        };

        Ok(CallToolResult::success(vec![Content::text(output)]))
    }

    #[rmcp::tool(description = "Get detailed information about a specific printer")]
    pub async fn get_printer_info(
        &self,
        Parameters(params): Parameters<PrinterNameParams>,
    ) -> Result<CallToolResult, McpError> {
        let printer = get_printer_by_name(&params.name);

        match printer {
            Some(p) => {
                let output = format!(
                    "Printer: {} {}\nSystem Name: {}\nDriver: {}\nURI: {}\nLocation: {}\nState: {}\nShared: {}",
                    p.name,
                    if p.is_default { "(default)" } else { "" },
                    p.system_name,
                    p.driver_name,
                    p.uri,
                    p.location,
                    state_to_string(&p.state),
                    p.is_shared
                );

                Ok(CallToolResult::success(vec![Content::text(output)]))
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.name
            ))])),
        }
    }

    #[rmcp::tool(description = "Get the system default printer")]
    pub async fn get_default_printer(
        &self,
        Parameters(_params): Parameters<EmptyParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_default_printer() {
            Some(p) => {
                let output = format!(
                    "Default Printer: {}\nSystem Name: {}\nDriver: {}\nURI: {}\nState: {}",
                    p.name,
                    p.system_name,
                    p.driver_name,
                    p.uri,
                    state_to_string(&p.state)
                );
                Ok(CallToolResult::success(vec![Content::text(output)]))
            }
            None => Ok(CallToolResult::success(vec![Content::text(
                "No default printer configured.",
            )])),
        }
    }

    #[rmcp::tool(description = "Print a file to a printer")]
    pub async fn print_file(
        &self,
        Parameters(params): Parameters<PrintFileParams>,
    ) -> Result<CallToolResult, McpError> {
        let printer = match &params.printer {
            Some(name) => get_printer_by_name(name),
            None => get_default_printer(),
        };

        match printer {
            Some(p) => {
                match p.print_file(&params.file_path, PrinterJobOptions::none()) {
                    Ok(job_id) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Print job submitted successfully.\nJob ID: {}\nPrinter: {}\nFile: {}",
                        job_id, p.name, params.file_path
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to print file: {}",
                        e
                    ))])),
                }
            }
            None => {
                let msg = match &params.printer {
                    Some(name) => format!("Printer '{}' not found.", name),
                    None => "No default printer configured.".to_string(),
                };
                Ok(CallToolResult::success(vec![Content::text(msg)]))
            }
        }
    }

    #[rmcp::tool(description = "Print text content to a printer")]
    pub async fn print_text(
        &self,
        Parameters(params): Parameters<PrintTextParams>,
    ) -> Result<CallToolResult, McpError> {
        let printer = match &params.printer {
            Some(name) => get_printer_by_name(name),
            None => get_default_printer(),
        };

        match printer {
            Some(p) => {
                match p.print(params.text.as_bytes(), PrinterJobOptions::none()) {
                    Ok(job_id) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Print job submitted successfully.\nJob ID: {}\nPrinter: {}\nContent length: {} bytes",
                        job_id, p.name, params.text.len()
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to print text: {}",
                        e
                    ))])),
                }
            }
            None => {
                let msg = match &params.printer {
                    Some(name) => format!("Printer '{}' not found.", name),
                    None => "No default printer configured.".to_string(),
                };
                Ok(CallToolResult::success(vec![Content::text(msg)]))
            }
        }
    }

    #[rmcp::tool(description = "List active print jobs for a printer")]
    pub async fn list_jobs(
        &self,
        Parameters(params): Parameters<PrinterNameParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_printer_by_name(&params.name) {
            Some(p) => {
                let jobs = p.get_active_jobs();
                if jobs.is_empty() {
                    Ok(CallToolResult::success(vec![Content::text(format!(
                        "No active jobs on printer '{}'.",
                        params.name
                    ))]))
                } else {
                    let mut result = format!("Active jobs on '{}':\n\n", params.name);
                    for job in &jobs {
                        result.push_str(&format!(
                            "• Job {}: {} ({:?})\n",
                            job.id, job.name, job.state
                        ));
                    }
                    Ok(CallToolResult::success(vec![Content::text(result)]))
                }
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.name
            ))])),
        }
    }

    #[rmcp::tool(description = "Cancel a print job")]
    pub async fn cancel_job(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_printer_by_name(&params.printer) {
            Some(p) => {
                match p.cancel_job(params.job_id) {
                    Ok(_) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Job {} cancelled on printer '{}'.",
                        params.job_id, params.printer
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to cancel job: {}",
                        e
                    ))])),
                }
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.printer
            ))])),
        }
    }

    #[rmcp::tool(description = "Pause a print job")]
    pub async fn pause_job(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_printer_by_name(&params.printer) {
            Some(p) => {
                match p.pause_job(params.job_id) {
                    Ok(_) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Job {} paused on printer '{}'.",
                        params.job_id, params.printer
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to pause job: {}",
                        e
                    ))])),
                }
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.printer
            ))])),
        }
    }

    #[rmcp::tool(description = "Resume a paused print job")]
    pub async fn resume_job(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_printer_by_name(&params.printer) {
            Some(p) => {
                match p.resume_job(params.job_id) {
                    Ok(_) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Job {} resumed on printer '{}'.",
                        params.job_id, params.printer
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to resume job: {}",
                        e
                    ))])),
                }
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.printer
            ))])),
        }
    }

    #[rmcp::tool(description = "Restart a print job")]
    pub async fn restart_job(
        &self,
        Parameters(params): Parameters<JobParams>,
    ) -> Result<CallToolResult, McpError> {
        match get_printer_by_name(&params.printer) {
            Some(p) => {
                match p.restart_job(params.job_id) {
                    Ok(_) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Job {} restarted on printer '{}'.",
                        params.job_id, params.printer
                    ))])),
                    Err(e) => Ok(CallToolResult::success(vec![Content::text(format!(
                        "Failed to restart job: {}",
                        e
                    ))])),
                }
            }
            None => Ok(CallToolResult::success(vec![Content::text(format!(
                "Printer '{}' not found.",
                params.printer
            ))])),
        }
    }
}

// ServerHandler implementation
#[rmcp::tool_handler]
impl ServerHandler for PrintersServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2024_11_05,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation::from_build_env(),
            instructions: Some(
                "Cross-platform printer management. List printers, print files/text, manage jobs."
                    .to_string(),
            ),
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Initialize logging
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .init();

    tracing::info!("Starting rmcp-printers v{}", env!("CARGO_PKG_VERSION"));

    // Create and run server
    let server = PrintersServer::new();
    let service = server.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;

    Ok(())
}
