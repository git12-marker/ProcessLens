//! Process detail, signature, module, network endpoint, and service DTOs.

use crate::availability::{Evidence, Field, InferenceReason, RelationState, TimestampMs};
use crate::identity::ProcessKey;
use serde::{Deserialize, Serialize};

/// Token elevation level observed for a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ElevationLevel {
    Limited,
    Standard,
    Elevated,
    System,
    Unknown,
}

/// Version-resource metadata extracted from a process executable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMetadata {
    pub company_name: Option<String>,
    pub product_name: Option<String>,
    pub file_description: Option<String>,
    pub file_version: Option<String>,
}

/// Outcome of an Authenticode embedded-signature check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureStatus {
    EmbeddedVerified,
    NoEmbeddedSignature,
    UntrustedChain,
    Invalid,
    ChainNotCached,
    Unavailable,
}

/// Details of an offline/cache-only or online signature verification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureInfo {
    pub status: SignatureStatus,
    pub signer: Field<String>,
    pub subject: Option<String>,
    pub issuer: Option<String>,
    pub checked_at_ms: TimestampMs,
    pub cache_only: bool,
    pub note: String,
    pub technical_code: Option<u32>,
}

/// Summary of a process's reported parent link and its evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParentLinkSummary {
    pub reported_ppid: u32,
    pub parent_key: Option<ProcessKey>,
    pub parent_name: Option<String>,
    pub state: RelationState,
    pub inference: Option<InferenceReason>,
    pub evidence: Evidence,
}

/// On-demand quick inspection details for one focus process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickDetail {
    pub key: ProcessKey,
    pub observed_at_ms: TimestampMs,
    pub image_path: Field<String>,
    pub command_line: Field<String>,
    pub user: Field<String>,
    pub session_id: Field<u32>,
    pub elevation: Field<ElevationLevel>,
    pub parent_link: Option<ParentLinkSummary>,
    pub signature: Option<Field<SignatureInfo>>,
    pub file_metadata: Field<FileMetadata>,
    pub working_set_bytes: Field<u64>,
    pub private_working_set_bytes: Field<u64>,
    pub commit_bytes: Field<u64>,
}

/// One loaded DLL or executable module mapped into a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleEntry {
    pub name: String,
    pub path: String,
    pub base_address: u64,
    pub size_bytes: u32,
    pub company_name: Option<String>,
}

/// Complete list of observed modules for a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleList {
    pub items: Vec<ModuleEntry>,
    pub checked_at_ms: TimestampMs,
    pub source: String,
}

/// Transport protocol for a network socket entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NetProtocol {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

/// One TCP or UDP endpoint attributed to a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkEndpoint {
    pub protocol: NetProtocol,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: Option<String>,
    pub remote_port: Option<u16>,
    pub state: Option<String>,
}

/// Complete list of observed network endpoints for a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointList {
    pub items: Vec<NetworkEndpoint>,
    pub checked_at_ms: TimestampMs,
    pub source: String,
}

/// One Windows service hosted by a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceEntry {
    pub service_name: String,
    pub display_name: String,
    pub state: String,
    pub start_type: Option<String>,
}

/// Complete list of Windows services hosted by a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceList {
    pub items: Vec<ServiceEntry>,
    pub checked_at_ms: TimestampMs,
    pub source: String,
}
