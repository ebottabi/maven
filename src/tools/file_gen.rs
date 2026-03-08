//! File generation tool — create structured output files.
//!
//! Supports:
//! - **XLSX** via Python openpyxl (executed through code sandbox)
//! - **PDF** via Python fpdf2 (executed through code sandbox)
//! - **CSV** — properly escaped CSV output (native Rust, no sandbox)
//!
//! For XLSX and PDF, the tool generates Python code and runs it through
//! the sandbox module directly (not via `tools::execute` to avoid recursion).

use crate::error::{AgentError, Result};

/// Generate a structured file from JSON data.
///
/// Arguments (JSON):
/// - `format`: "xlsx", "pdf", or "csv" (required)
/// - `path`: Output file path (default: output/<title>.<ext>)
/// - `title`: Document/sheet title
/// - `headers`: Array of column header strings
/// - `data`: Array of arrays (rows of values)
/// - `sheet_name`: Sheet name for XLSX (default: "Sheet1")
/// - `content`: Text content for PDF (paragraphs separated by newlines)
pub async fn generate(arguments: &str) -> Result<String> {
    let args: serde_json::Value = serde_json::from_str(arguments)?;

    let format = args["format"].as_str().unwrap_or_default();
    if format.is_empty() {
        return Ok("Error: 'format' is required (xlsx, pdf, csv)".into());
    }

    match format {
        "xlsx" => generate_xlsx(&args).await,
        "pdf" => generate_pdf(&args).await,
        "csv" => generate_csv(&args),
        _ => Ok(format!("Unsupported format '{}'. Use: xlsx, pdf, csv", format)),
    }
}

/// Generate an XLSX spreadsheet via Python openpyxl in the sandbox.
async fn generate_xlsx(args: &serde_json::Value) -> Result<String> {
    let title = args["title"].as_str().unwrap_or("export");
    let headers = extract_string_array(&args["headers"]);
    let data = extract_data_rows(&args["data"]);
    let sheet_name = args["sheet_name"].as_str().unwrap_or("Sheet1");

    let path = args["path"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("output/{}.xlsx", sanitize_filename(title)));

    // Ensure parent directory exists
    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let headers_json = serde_json::to_string(&headers).unwrap_or_else(|_| "[]".into());
    let data_json = serde_json::to_string(&data).unwrap_or_else(|_| "[]".into());

    // Build Python code — use triple-quoted strings to avoid escape issues
    let python_code = format!(
        r#"import json, sys

headers = json.loads('''{headers_json}''')
data = json.loads('''{data_json}''')
path = '''{path}'''
sheet_name = '''{sheet_name}'''

try:
    from openpyxl import Workbook
    from openpyxl.styles import Font, PatternFill, Alignment, Border, Side
except ImportError:
    import csv
    csv_path = path.replace('.xlsx', '.csv')
    with open(csv_path, 'w', newline='') as f:
        w = csv.writer(f)
        if headers:
            w.writerow(headers)
        for row in data:
            w.writerow(row)
    print(f"openpyxl not available. Saved as CSV: {{csv_path}} ({{len(data)}} rows)")
    sys.exit(0)

wb = Workbook()
ws = wb.active
ws.title = sheet_name

header_font = Font(bold=True, color="FFFFFF")
header_fill = PatternFill(start_color="4472C4", end_color="4472C4", fill_type="solid")
thin_border = Border(
    left=Side(style='thin'), right=Side(style='thin'),
    top=Side(style='thin'), bottom=Side(style='thin')
)

if headers:
    for col, header in enumerate(headers, 1):
        cell = ws.cell(row=1, column=col, value=header)
        cell.font = header_font
        cell.fill = header_fill
        cell.alignment = Alignment(horizontal='center')
        cell.border = thin_border

start_row = 2 if headers else 1
for row_idx, row_data in enumerate(data):
    for col_idx, value in enumerate(row_data):
        cell = ws.cell(row=start_row + row_idx, column=col_idx + 1, value=value)
        cell.border = thin_border

for col in ws.columns:
    max_len = 0
    col_letter = col[0].column_letter
    for cell in col:
        if cell.value:
            max_len = max(max_len, len(str(cell.value)))
    ws.column_dimensions[col_letter].width = min(max_len + 4, 50)

wb.save(path)
print(f"Saved XLSX: {{path}} ({{len(data)}} rows, {{len(headers)}} columns)")
"#,
        headers_json = headers_json,
        data_json = data_json,
        path = path,
        sheet_name = sheet_name,
    );

    let exec_args = serde_json::json!({
        "code": python_code,
        "language": "python",
        "timeout": 30,
    });

    // Call sandbox directly to avoid recursion through tools::execute
    super::sandbox::execute(&exec_args.to_string()).await
}

/// Generate a PDF document via Python fpdf2 in the sandbox.
async fn generate_pdf(args: &serde_json::Value) -> Result<String> {
    let title = args["title"].as_str().unwrap_or("Document");
    let content = args["content"].as_str().unwrap_or("");
    let headers = extract_string_array(&args["headers"]);
    let data = extract_data_rows(&args["data"]);

    let path = args["path"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("output/{}.pdf", sanitize_filename(title)));

    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let headers_json = serde_json::to_string(&headers).unwrap_or_else(|_| "[]".into());
    let data_json = serde_json::to_string(&data).unwrap_or_else(|_| "[]".into());

    let python_code = format!(
        r##"import json, sys

title = '''{title}'''
content = '''{content}'''
headers = json.loads('''{headers_json}''')
data = json.loads('''{data_json}''')
path = '''{path}'''

NL = chr(10)
try:
    from fpdf import FPDF
except ImportError:
    text_path = path.replace('.pdf', '.txt')
    with open(text_path, 'w') as f:
        f.write("# " + title + NL + NL)
        if content:
            f.write(content + NL + NL)
        if headers:
            f.write(" | ".join(str(h) for h in headers) + NL)
            f.write("-" * (len(headers) * 15) + NL)
            for row in data:
                f.write(" | ".join(str(v) for v in row) + NL)
    print(f"fpdf2 not available. Saved as text: {{text_path}}")
    sys.exit(0)

pdf = FPDF()
pdf.add_page()
pdf.set_auto_page_break(auto=True, margin=15)

pdf.set_font('Helvetica', 'B', 16)
pdf.cell(0, 12, title, new_x="LMARGIN", new_y="NEXT")
pdf.ln(4)

if content:
    pdf.set_font('Helvetica', '', 11)
    for paragraph in content.split('\n'):
        if paragraph.strip():
            pdf.multi_cell(0, 6, paragraph.strip())
            pdf.ln(3)

if headers and data:
    pdf.ln(5)
    pdf.set_font('Helvetica', 'B', 10)
    col_width = (pdf.w - 20) / max(len(headers), 1)
    for h in headers:
        pdf.cell(col_width, 8, str(h)[:30], border=1)
    pdf.ln()
    pdf.set_font('Helvetica', '', 9)
    for row in data:
        for val in row:
            pdf.cell(col_width, 7, str(val)[:30], border=1)
        pdf.ln()

pdf.output(path)
print(f"Saved PDF: {{path}} ({{len(data)}} data rows)")
"##,
        title = title.replace("'''", "\"\"\""),
        content = content.replace("'''", "\"\"\""),
        headers_json = headers_json,
        data_json = data_json,
        path = path,
    );

    let exec_args = serde_json::json!({
        "code": python_code,
        "language": "python",
        "timeout": 30,
    });

    super::sandbox::execute(&exec_args.to_string()).await
}

/// Generate a properly escaped CSV file (native Rust, no sandbox).
fn generate_csv(args: &serde_json::Value) -> Result<String> {
    let title = args["title"].as_str().unwrap_or("export");
    let headers = extract_string_array(&args["headers"]);
    let data = extract_data_rows(&args["data"]);

    let path = args["path"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("output/{}.csv", sanitize_filename(title)));

    if let Some(parent) = std::path::Path::new(&path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut output = String::new();

    if !headers.is_empty() {
        output.push_str(&csv_encode_row(&headers));
        output.push('\n');
    }

    for row in &data {
        let str_row: Vec<String> = row.iter().map(|v| value_to_string(v)).collect();
        output.push_str(&csv_encode_row(&str_row));
        output.push('\n');
    }

    std::fs::write(&path, &output).map_err(|e| AgentError::Tool {
        tool: "file_generate".into(),
        message: format!("Failed to write CSV: {e}"),
    })?;

    Ok(format!(
        "Saved CSV: {} ({} rows, {} columns)",
        path,
        data.len(),
        headers.len().max(data.first().map_or(0, |r| r.len()))
    ))
}

/// CSV-encode a single row with proper escaping.
fn csv_encode_row(values: &[String]) -> String {
    values
        .iter()
        .map(|v| {
            if v.contains(',') || v.contains('"') || v.contains('\n') {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn extract_string_array(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|arr| arr.iter().map(|v| value_to_string(v)).collect())
        .unwrap_or_default()
}

fn extract_data_rows(value: &serde_json::Value) -> Vec<Vec<serde_json::Value>> {
    value
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|row| row.as_array().cloned())
                .collect()
        })
        .unwrap_or_default()
}

fn value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => c,
            ' ' => '_',
            _ => '_',
        })
        .collect::<String>()
        .to_lowercase()
}
