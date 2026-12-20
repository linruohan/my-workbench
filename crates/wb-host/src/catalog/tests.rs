use super::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn scratch() -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("wb-skills-{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn discovers_nested_skill_md_and_frontmatter() {
    let root = scratch();
    let skill = root.join("algorithmic-art");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
            skill.join("SKILL.md"),
            "---\nname: algorithmic-art\ndescription: Creating algorithmic art using p5.js.\n---\n\n# Title\n",
        )
        .unwrap();
    let nested = root.join("group").join("canvas");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("SKILL.md"), "# canvas\n\nDraw things.\n").unwrap();
    fs::create_dir_all(root.join(".hidden").join("secret")).unwrap();
    fs::write(
        root.join(".hidden").join("secret").join("SKILL.md"),
        "---\ndescription: no\n---\n",
    )
    .unwrap();
    fs::write(root.join("notes.md"), "# notes\n\nA loose skill.\n").unwrap();
    fs::write(root.join("README.md"), "# readme\n\nSkip me.\n").unwrap();

    let found = list_skills(&[root.display().to_string()]);
    let names: Vec<_> = found.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"algorithmic-art"), "{names:?}");
    assert!(names.contains(&"canvas"), "{names:?}");
    assert!(names.contains(&"notes"), "{names:?}");
    assert!(
        !names
            .iter()
            .any(|name| *name == "secret" || *name == "README")
    );
    let art = found.iter().find(|s| s.name == "algorithmic-art").unwrap();
    assert_eq!(art.summary, "Creating algorithmic art using p5.js.");
    let canvas = found.iter().find(|s| s.name == "canvas").unwrap();
    assert_eq!(canvas.summary, "Draw things.");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn root_directory_itself_is_a_skill() {
    let root = scratch();
    fs::write(
        root.join("SKILL.md"),
        "---\ndescription: Root skill body.\n---\n# Inside\n",
    )
    .unwrap();
    let inner = root.join("extra");
    fs::create_dir_all(&inner).unwrap();
    fs::write(inner.join("SKILL.md"), "---\ndescription: inner\n---\n").unwrap();
    let found = list_skills(&[root.display().to_string()]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, root.file_name().unwrap().to_str().unwrap());
    assert_eq!(found[0].summary, "Root skill body.");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn folded_description_is_joined() {
    let root = scratch();
    let skill = root.join("writer");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\ndescription: >\n  Writes clearly\n  and briefly.\n---\n",
    )
    .unwrap();
    let found = list_skills_in(&root.display().to_string());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].summary, "Writes clearly and briefly.");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn paths_ignore_trailing_separator() {
    assert!(paths_equal(r"D:\skills", r"D:\skills\"));
    assert!(paths_equal(r"D:\skills", "D:/skills"));
    assert!(path_is_within(r"D:\skills\a\SKILL.md", r"D:\skills"));
    assert!(!path_is_within(r"D:\skills-extra\a", r"D:\skills"));
}
