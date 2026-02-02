use crate::clap_parser::clap_parser::Args;
use crate::helpers::{print_banner, print_separator};
use crate::postgres_keywords::keywords::get_postgres_keywords;
use anyhow::Context;
use clap::Parser;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::task::JoinSet;
use tokio::time::Instant;
use tokio::{fs, io};

mod clap_parser;
mod helpers;
mod postgres_keywords;
mod version;

async fn ensure_directory_exists_and_empty(dir: &PathBuf) -> anyhow::Result<()> {
    if !dir.exists() {
        fs::create_dir_all(&dir)
            .await
            .with_context(|| "Failed to create directory".to_string())?;
    } else {
        let mut entries = fs::read_dir(dir).await?;
        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if path.is_file() {
                fs::remove_file(path).await?;
            }
        }
    }
    Ok(())
}

async fn list_files(dir: &PathBuf) -> io::Result<Vec<PathBuf>> {
    let mut entries = fs::read_dir(dir).await?;
    let mut files = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.is_file() {
            files.push(path);
        }
    }
    Ok(files)
}

async fn read_file(file: &PathBuf) -> anyhow::Result<String> {
    let content = tokio::fs::read_to_string(file)
        .await
        .with_context(|| format!("Failed to read file: {}", file.to_str().unwrap()))?;
    Ok(content)
}

async fn process_line(line: &str, all_keywords: Arc<HashSet<String>>, result: &mut Vec<String>) {
    let split: Vec<String> = line
        .split(' ')
        .map(|w| w.replace("(", " ").replace(")", " ").trim().to_uppercase())
        .filter(|w| !w.is_empty())
        .collect();

    for word in split.iter() {
        for keyword in all_keywords.iter() {
            if word.contains(keyword) {
                result.push(word.to_string());
                break;
            }
        }
    }
}

async fn write_lines_to_file(file: &PathBuf, lines: &Vec<String>) -> anyhow::Result<()> {
    let content = lines.join("\n");

    fs::write(file, content)
        .await
        .with_context(|| format!("Failed to write file: {}", file.to_str().unwrap()))?;
    Ok(())
}

async fn process_file_content(
    file: &PathBuf,
    content: &str,
    all_keywords: Arc<HashSet<String>>,
) -> anyhow::Result<()> {
    let mut result: Vec<String> = Vec::new();
    for line in content.lines() {
        process_line(line, all_keywords.clone(), &mut result).await;
    }
    if !result.is_empty() {
        write_lines_to_file(file, &result).await?;
    }
    Ok(())
}

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let now = Instant::now();
    let args = Args::parse();
    if !args.suppress_banner {
        print_separator();
        print_banner();
        print_separator();
    }
    let input_dir_name = &args.input_directory;
    let input_dir = PathBuf::from(input_dir_name);
    let mut output_dir = PathBuf::from(input_dir_name);
    output_dir.push("OUTPUT");
    ensure_directory_exists_and_empty(&output_dir)
        .await
        .unwrap();
    let files = list_files(&input_dir).await;
    // region Keywords
    let mut all_keywords = HashSet::<String>::new();
    if let Some(keywords_file_name) = &args.keywords_file_name {
        let all_keywords_vec: Vec<String> = fs::read_to_string(keywords_file_name)
            .await
            .unwrap()
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| line.to_uppercase())
            .collect();
        all_keywords.extend(all_keywords_vec);
    }
    if args.load_postgres_keywords {
        //all_keywords.insert("".to_string());
        all_keywords.extend(get_postgres_keywords());
    }
    // endregion
    let all_keywords = Arc::new(all_keywords);
    let mut join_set = JoinSet::new();
    for file in files.unwrap() {
        let output_file = output_dir.join(file.file_name().unwrap());
        let all_keywords = all_keywords.clone();
        join_set.spawn(async move {
            let file_content = read_file(&file).await;
            process_file_content(&output_file, &file_content.unwrap(), all_keywords).await
        });
    }
    let _ = join_set.join_all().await;
    if !args.suppress_banner {
        println!("DONE!");
        let elapsed = now.elapsed();
        println!("Elapsed: {:.2?}", elapsed);
        print_separator()
    }
}
