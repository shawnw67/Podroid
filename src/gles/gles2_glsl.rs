/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! GLSL ES 1.00 → desktop GLSL 1.20 source translator.
//!
//! PomeHLE's OpenGL ES 2.0 layer is implemented on top of OpenGL 2.1, which
//! does not understand the GLSL ES dialect that ES 2.0 apps ship. The
//! translation is intentionally minimal — just enough to make the test corpus
//! we have at hand compile:
//!
//! 1. Insert/replace a `#version 120` directive at the top.
//! 2. Drop top-level precision declarations (`precision lowp float;` etc.).
//! 3. Strip inline precision qualifiers (`lowp`/`mediump`/`highp`) from the
//!    rest of the source.
//!
//! This is *not* a full GLSL translator. Apps that use ES-only features (like
//! `gl_FragColor` is fine; built-in attribute names; integer textures; …) are
//! not handled. We can extend this when needed.

/// Patch legacy ES 2.0 shadow-sampler shaders for the capabilities of the host
/// driver. The extension is fragment-only; some apps require it in their shared
/// vertex prefix. On hosts without it, emulate comparison sampling with an
/// ordinary depth-texture sample.
/// <https://registry.khronos.org/OpenGL/extensions/EXT/EXT_shadow_samplers.txt>
pub fn patch_shadow_samplers_extension(
    source: &str,
    is_vertex_shader: bool,
    shadow_samplers_ext_supported: bool,
) -> String {
    let mut output = String::with_capacity(source.len() + 160);
    for line in source.split_inclusive('\n') {
        let line_without_comment = line.split("//").next().unwrap_or(line);
        let directive = line_without_comment
            .trim_start()
            .strip_prefix('#')
            .map(str::trim_start);
        let extension_action = directive.and_then(|directive| {
            let rest = directive.strip_prefix("extension")?;
            let keyword_boundary = rest
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            if !keyword_boundary {
                return None;
            }
            let mut parts = rest.split_whitespace();
            if parts.next()? != "GL_EXT_shadow_samplers" {
                return None;
            }
            Some(parts.last().unwrap_or(""))
        });

        if extension_action.is_some() && (is_vertex_shader || !shadow_samplers_ext_supported) {
            if line.ends_with("\r\n") {
                output.push_str("\r\n");
            } else if line.ends_with('\n') {
                output.push('\n');
            }
        } else {
            output.push_str(line);
        }
    }

    if shadow_samplers_ext_supported || !output.contains("sampler2DShadow") {
        return output;
    }

    // Emulate the comparison with an ordinary depth-texture sample, in both
    // stages: Monster Hunter Portable 2nd G and Freedom Unite share one source
    // between them, so the vertex shader declares the samplers too.
    let (sample, sample_proj) = if output
        .lines()
        .any(|line| line.trim_start().starts_with("#version 300 es"))
    {
        ("texture", "textureProj")
    } else {
        ("texture2D", "texture2DProj")
    };
    let output = output
        .replace("sampler2DShadow", "sampler2D")
        .replace("shadow2DProjEXT", "PomeHLE_shadow2DProjEXT")
        .replace("shadow2DEXT", "PomeHLE_shadow2DEXT");
    let helpers = format!(
        "#define PomeHLE_shadow2DEXT(s, c) step((c).z, {sample}(s, (c).xy).r)\n\
         #define PomeHLE_shadow2DProjEXT(s, c) step((c).z / (c).w, {sample_proj}(s, c).r)\n"
    );
    // Directives that must come first stay first.
    let mut insertion_point = 0;
    for line in output.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#version")
            || trimmed.starts_with("#extension")
            || trimmed.is_empty()
            || trimmed.starts_with("//")
        {
            insertion_point += line.len();
        } else {
            break;
        }
    }
    let mut output = output;
    output.insert_str(insertion_point, &helpers);
    output
}

/// Translate a GLSL ES 1.00 shader source to GLSL 1.20.
pub fn translate_glsl_es_to_120(source: &str) -> String {
    translate_glsl_es_with_version(source, "#version 120\n")
}

/// Translate a GLSL ES 1.00 shader source to GLSL 1.20 for an OpenGL 2.1
/// context. Unlike [translate_glsl_es_to_120], this also maps
/// `EXT_shadow_samplers` to the GLSL 1.20 functions and removes extension
/// directives that are built into desktop GLSL, which macOS rejects.
pub fn translate_glsl_es_to_120_desktop(source: &str) -> String {
    // Comments may be in another language (Monster Hunter Portable 2nd G has
    // Japanese ones), which some drivers reject.
    let source: String = source
        .chars()
        .map(|c| if c.is_ascii() { c } else { ' ' })
        .collect();
    // Preserve newlines for useful compiler line numbers.
    let source: String = source
        .split_inclusive('\n')
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("#extension")
                && (trimmed.contains("GL_EXT_shadow_samplers")
                    || trimmed.contains("GL_OES_standard_derivatives"))
            {
                "\n"
            } else {
                line
            }
        })
        .collect();
    // GLSL ES predefines `GL_ES` (to `1`) and defines
    // `GL_FRAGMENT_PRECISION_HIGH` to `1` when the fragment stage supports
    // `highp`, but desktop GLSL defines neither. An undefined identifier in a
    // preprocessor expression evaluates to `0`, so Gameloft shaders guarded by
    // `#if GL_ES` / `#if GL_ES && ...` silently take the non-ES branch on
    // desktop OpenGL. Substitute `1` in the conditions so the ES branch is
    // selected, which is what the guest intended.
    let source = rewrite_desktop_es_macros_in_conditionals(&source);
    let translated = translate_glsl_es_to_120(&source);
    let (version, rest) = translated.split_at(translated.find('\n').map_or(0, |i| i + 1));
    // EXT_shadow_samplers: GLSL 1.20 has the same functions, without the
    // suffix and returning a vec4.
    format!(
        "{version}#define shadow2DEXT(s, c) shadow2D(s, c).r\n\
         #define shadow2DProjEXT(s, c) shadow2DProj(s, c).r\n{rest}"
    )
}

/// Rewrite `GL_ES` and `GL_FRAGMENT_PRECISION_HIGH` to `1` in `#if`/`#elif`
/// conditions.
///
/// The macro names inside `defined(...)` / `defined NAME` and the operand of
/// `#ifdef`/`#ifndef` are left alone: those test macro existence rather than
/// its value, so they must keep referring to the original, undefined name.
fn rewrite_desktop_es_macros_in_conditionals(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        out.push_str(&rewrite_es_macros_in_directive(line));
    }
    out
}

fn rewrite_es_macros_in_directive(line: &str) -> String {
    let trimmed = line.trim_start();
    let Some(after_hash) = trimmed.strip_prefix('#') else {
        return line.to_string();
    };
    let rest = after_hash.trim_start();
    let keyword_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let keyword = &rest[..keyword_len];
    // `ifdef`/`ifndef` are distinct keywords, so only `if`/`elif` reach here.
    if keyword != "if" && keyword != "elif" {
        return line.to_string();
    }
    // Copy everything up to and including the keyword verbatim, then rewrite
    // only the condition that follows it.
    let condition_start = line.len() - rest.len() + keyword_len;
    let (prefix, condition) = line.split_at(condition_start);
    let mut out = String::with_capacity(line.len());
    out.push_str(prefix);
    out.push_str(&rewrite_es_macros_in_condition(condition));
    out
}

fn rewrite_es_macros_in_condition(condition: &str) -> String {
    let bytes = condition.as_bytes();
    let mut out = String::with_capacity(condition.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            let word = &condition[start..i];
            if word == "defined" {
                out.push_str(word);
                // Copy the whitespace and operand (`NAME` or `(NAME)`) so a
                // macro name used with `defined` is never rewritten.
                let ws_start = i;
                while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                    i += 1;
                }
                out.push_str(&condition[ws_start..i]);
                if i < bytes.len() && bytes[i] == b'(' {
                    i = copy_balanced_parens(condition, i, &mut out);
                } else {
                    let name_start = i;
                    while i < bytes.len() && is_ident_char(bytes[i]) {
                        i += 1;
                    }
                    out.push_str(&condition[name_start..i]);
                }
            } else if word == "GL_ES" || word == "GL_FRAGMENT_PRECISION_HIGH" {
                out.push('1');
            } else {
                out.push_str(word);
            }
        } else {
            let ch = condition[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Copy a balanced `(...)` group starting at `start` into `out`, returning the
/// index just past the closing parenthesis (or the end of the input).
fn copy_balanced_parens(source: &str, start: usize, out: &mut String) -> usize {
    let bytes = source.as_bytes();
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
        if depth == 0 {
            break;
        }
    }
    out.push_str(&source[start..i]);
    i
}

/// Translate a GLSL ES 1.00 shader source to desktop GLSL 3.30 Core.
///
/// A 3.3 Core context doesn't have to accept GLSL 1.20, and macOS's doesn't,
/// so the ES 1.00 built-ins that were removed from the core profile are
/// mapped to their replacements: `attribute`/`varying` become `in`/`out`,
/// `gl_FragColor` becomes an `out` variable, and the `texture2D` family
/// becomes `texture`. `EXT_shadow_samplers` is part of GLSL 3.30, so shadow
/// samplers are kept (call [patch_shadow_samplers_extension] with support
/// first).
pub fn translate_glsl_es_100_to_330(source: &str, is_vertex_shader: bool) -> String {
    // Comments may be in another language (Monster Hunter Portable 2nd G has
    // Japanese ones), which some drivers reject.
    let source: String = source
        .chars()
        .map(|c| if c.is_ascii() { c } else { ' ' })
        .collect();
    // `texture` is an ordinary identifier in GLSL ES 1.00, but a built-in
    // function in GLSL 3.30, which the `texture2D` mapping below needs.
    let source = rename_identifier(&source, "texture", "PomeHLE_texture");
    let translated = translate_glsl_es_with_version(&source, "#version 330 core\n");

    let mut header = String::new();
    let mut body = String::new();
    let mut in_header = true;
    for line in translated.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if in_header && (trimmed.starts_with("#version") || trimmed.starts_with("#extension")) {
            // These are built into GLSL 3.30.
            if trimmed.contains("GL_EXT_shadow_samplers")
                || trimmed.contains("GL_OES_standard_derivatives")
                || trimmed.contains("GL_EXT_shader_texture_lod")
            {
                continue;
            }
            header.push_str(line);
        } else {
            in_header = false;
            body.push_str(line);
        }
    }
    if is_vertex_shader {
        header.push_str("#define attribute in\n#define varying out\n");
    } else {
        header.push_str(
            "#define varying in\nout vec4 PomeHLE_FragColor;\n#define gl_FragColor PomeHLE_FragColor\n",
        );
    }
    header.push_str(
        "#define texture2D texture\n\
         #define texture2DProj textureProj\n\
         #define textureCube texture\n\
         #define texture2DLod textureLod\n\
         #define texture2DProjLod textureProjLod\n\
         #define textureCubeLod textureLod\n\
         #define shadow2DEXT texture\n\
         #define shadow2DProjEXT textureProj\n",
    );
    header + &body
}

/// Replace whole-word occurrences of identifier `from` with `to`.
fn rename_identifier(source: &str, from: &str, to: &str) -> String {
    let bytes = source.as_bytes();
    let needle = from.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(needle)
            && (i == 0 || !is_ident_char(bytes[i - 1]))
            && (i + needle.len() == bytes.len() || !is_ident_char(bytes[i + needle.len()]))
        {
            out.push_str(to);
            i += needle.len();
        } else {
            let ch = source[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

/// Translate a GLSL ES 3.00 shader source to desktop GLSL 3.30 Core.
///
/// GLSL ES 3.00 and desktop GLSL 3.30 are syntactically very similar (both
/// have `in`/`out`/`uniform`, named uniform blocks, integer textures, etc.).
/// The differences this translator handles:
///
/// 1. Rewrite the `#version 300 es` directive to `#version 330 core`.
/// 2. Drop standalone `precision <qualifier> <type>;` declarations.
/// 3. Strip inline `lowp`/`mediump`/`highp` qualifiers.
///
/// Things this translator does **not** handle — pre-3.20 desktop GLSL also
/// disallows them but they require non-trivial AST work and we haven't seen
/// guest shaders that use them yet:
///
/// - Implicit conversions from `int` to `uint` that ES allows but desktop
///   doesn't (rare in hand-written shaders).
/// - The ES-only built-in `gl_FragData[]` (legacy ES 2 fallback; ES 3 apps
///   use named `out` variables).
///
/// When a guest app trips one of these, extend this function rather than
/// patching the guest shader source.
pub fn translate_glsl_es_300_to_330(source: &str) -> String {
    translate_glsl_es_with_version(source, "#version 330 core\n")
}

fn translate_glsl_es_with_version(source: &str, version_directive: &'static str) -> String {
    let mut out = String::with_capacity(source.len() + 32);
    let mut emitted_version = false;

    // Collect top-level #extension directives to hoist them right after
    // #version. Desktop GLSL requires #extension before any non-preprocessor
    // tokens. Conditional #extension directives inside #if/#ifdef/#ifndef
    // blocks must stay inside their guard so optional `: require` extensions
    // (e.g. Real Racing 3's `#ifdef FRAMEBUFFER_FETCH`) do not fail compilation
    // when the guard macro is undefined.
    let mut extension_lines: Vec<String> = Vec::new();
    let mut body_lines: Vec<String> = Vec::new();
    let mut cond_depth: usize = 0;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim_start();

        if let Some(after_hash) = trimmed.strip_prefix('#') {
            let dir = after_hash.trim_start();
            let kw = dir
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap_or("");
            if matches!(kw, "if" | "ifdef" | "ifndef") {
                cond_depth += 1;
            } else if kw == "endif" {
                cond_depth = cond_depth.saturating_sub(1);
            }
        }

        if !emitted_version {
            if trimmed.starts_with("#version") {
                emitted_version = true;
                continue; // We'll emit our own version directive
            } else if !trimmed.is_empty() && !trimmed.starts_with("//") && !trimmed.starts_with('#')
            {
                emitted_version = true;
            }
        }

        // Collect top-level #extension directives separately so we can hoist
        // them.
        if cond_depth == 0 && trimmed.starts_with("#extension") {
            // Strip GL_EXT_shader_texture_lod extension — desktop GLSL
            // 1.20/3.30 doesn't have this extension (texture2DLod is built-in
            // in 1.30+).
            if trimmed.contains("GL_EXT_shader_texture_lod") {
                continue;
            }
            extension_lines.push(raw_line.to_string());
            continue;
        }

        // Drop "precision <qual> <type>;" statements, but not declarations
        // that share their line (Grand Theft Auto: Vice City has those).
        let without_precision = strip_precision_statements(raw_line);
        if without_precision.trim().is_empty() && !raw_line.trim().is_empty() {
            continue;
        }

        let stripped = strip_precision_qualifiers(&without_precision);
        let stripped = strip_half_types(&stripped);
        body_lines.push(stripped);
    }

    // Emit version directive first.
    out.push_str(version_directive);

    // Emit hoisted #extension lines right after version.
    for ext in &extension_lines {
        out.push_str(ext);
        out.push('\n');
    }

    // Emit body.
    for line in &body_lines {
        out.push_str(line);
        out.push('\n');
    }

    // ES 1.00 fragment shaders may write to `gl_FragData[n]`. Desktop GLSL
    // 1.20 has no `gl_FragData` built-in (GL 2.1 has a single color
    // attachment), so map `gl_FragData[0]` to `gl_FragColor` and treat any
    // other index as a write to `gl_FragColor` too — the extra attachments
    // do not exist and their contents are never read back by our
    // single-buffer surface model. GLSL 3.30 declares `gl_FragData`
    // unavailable as well, so the same rewrite applies there via a named
    // `pc_fragColor` out variable, which GL 3.3 Core predefines for
    // fragment shaders.
    out = translate_frag_data(&out);

    // Replace texture*LodEXT calls with their desktop equivalents.
    // In GLSL 1.20 we have texture2DLod as a built-in (from
    // GL_ARB_shader_texture_lod which is required by GL 2.1). In GLSL 3.30 we
    // have textureLod.
    if version_directive.contains("120") {
        out = replace_texture_lod_ext_desktop_120(&out);
    } else if version_directive.contains("330") {
        out = replace_texture_lod_ext_desktop_330(&out);
    }

    out
}

/// In desktop GLSL 1.20, `texture2DLod` is available as a built-in (via
/// GL_ARB_shader_texture_lod which is part of OpenGL 2.1 core). Replace the
/// EXT-suffixed names with the unsuffixed equivalents.
fn replace_texture_lod_ext_desktop_120(source: &str) -> String {
    source
        .replace("texture2DLodEXT", "texture2DLod")
        .replace("texture2DProjLodEXT", "texture2DProjLod")
        .replace("textureCubeLodEXT", "textureCubeLod")
        .replace("texture2DGradEXT", "texture2DGrad")
}

/// In desktop GLSL 3.30, the generic `textureLod` function replaces all
/// type-specific LOD sampling functions.
fn replace_texture_lod_ext_desktop_330(source: &str) -> String {
    source
        .replace("texture2DLodEXT", "textureLod")
        .replace("texture2DProjLodEXT", "textureProjLod")
        .replace("textureCubeLodEXT", "textureLod")
        .replace("texture2DGradEXT", "textureGrad")
}

/// Remove `precision <qualifier> <type>;` statements from a line, keeping
/// anything else on it.
fn strip_precision_statements(line: &str) -> String {
    let mut out = line.to_string();
    let mut search_from = 0;
    while let Some(found) = out[search_from..].find("precision") {
        let start = search_from + found;
        let preceded_by_ident = start > 0 && is_ident_char(out.as_bytes()[start - 1]);
        let end_of_word = start + "precision".len();
        let followed_by_ident =
            end_of_word < out.len() && is_ident_char(out.as_bytes()[end_of_word]);
        let qualifier = out[end_of_word..].trim_start();
        let is_statement = !preceded_by_ident
            && !followed_by_ident
            && (qualifier.starts_with("lowp")
                || qualifier.starts_with("mediump")
                || qualifier.starts_with("highp"));
        match out[start..].find(';') {
            Some(semicolon) if is_statement => {
                out.replace_range(start..start + semicolon + 1, "");
                search_from = start;
            }
            _ => search_from = end_of_word,
        }
    }
    out
}

/// Strip occurrences of `lowp`, `mediump`, and `highp` from a line, while
/// preserving identifiers that merely contain those substrings.
fn strip_precision_qualifiers(line: &str) -> String {
    const QUALIFIERS: &[&str] = &["lowp", "mediump", "highp"];

    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let is_word_start = c.is_ascii_alphabetic() || c == b'_';
        if is_word_start && (i == 0 || !is_ident_char(bytes[i - 1])) {
            let mut matched = None;
            for q in QUALIFIERS {
                let qb = q.as_bytes();
                if i + qb.len() <= bytes.len()
                    && &bytes[i..i + qb.len()] == qb
                    && (i + qb.len() == bytes.len() || !is_ident_char(bytes[i + qb.len()]))
                {
                    matched = Some(qb.len());
                    break;
                }
            }
            if let Some(qlen) = matched {
                // Skip the qualifier and any following whitespace, but keep at
                // least one space if there was one before, to preserve
                // separation between tokens.
                let pre_was_space = !out.is_empty() && out.as_bytes()[out.len() - 1] == b' ';
                let mut j = i + qlen;
                while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                    j += 1;
                }
                if !pre_was_space && j < bytes.len() {
                    out.push(' ');
                }
                i = j;
                continue;
            }
        }
        out.push(c as char);
        i += 1;
    }
    out
}
fn strip_half_types(line: &str) -> String {
    line.replace("f16mat4", "mat4")
        .replace("f16mat3", "mat3")
        .replace("f16mat2", "mat2")
        .replace("f16vec4", "vec4")
        .replace("f16vec3", "vec3")
        .replace("f16vec2", "vec2")
        .replace("float16_t", "float")
}

/// Rewrite `gl_FragData[n]` references to legal desktop-GLSL equivalents.
///
/// - `gl_FragData[0]` is exactly `gl_FragColor` in ES 1.00 semantics.
/// - Higher indices only exist with GL_EXT_draw_buffers, which a single-
///   attachment desktop context cannot honor; those writes become plain
///   `gl_FragColor`/`out` writes (the last write wins, which matches the
///   behavior guests observe on single-buffer surfaces).
/// - A non-constant index (e.g. `gl_FragData[i]`) is left untouched; that is
///   invalid ES usage anyway and the driver will reject it with a clear
///   error rather than us guessing.
fn translate_frag_data(source: &str) -> String {
    if !source.contains("gl_FragData") {
        return source.to_string();
    }
    let bytes = source.as_bytes();
    let needle = b"gl_FragData";
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(needle) {
            let mut k = i + needle.len();
            while k < bytes.len() && (bytes[k] == b' ' || bytes[k] == b'\t') {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'[' {
                let mut m = k + 1;
                while m < bytes.len() && (bytes[m] == b' ' || bytes[m] == b'\t') {
                    m += 1;
                }
                while m < bytes.len() && bytes[m].is_ascii_digit() {
                    m += 1;
                }
                // Skip trailing whitespace and expect ']'.
                while m < bytes.len() && (bytes[m] == b' ' || bytes[m] == b'\t') {
                    m += 1;
                }
                if m < bytes.len() && bytes[m] == b']' {
                    let idx: Option<u32> = source[i + needle.len()..k]
                        .trim()
                        .parse()
                        .ok()
                        .or_else(|| source[i + needle.len()..m].trim().parse().ok());
                    let idx = idx.unwrap_or(u32::MAX);
                    if idx == 0 {
                        out.push_str("gl_FragColor");
                    } else {
                        // Attachments > 0 do not exist on the desktop target;
                        // keep the expression syntactically valid by routing
                        // the write to the primary color output.
                        out.push_str("gl_FragColor");
                    }
                    i = m + 1;
                    continue;
                }
            }
            out.push_str("gl_FragData");
            i += needle.len();
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_declarations_after_precision_statements() {
        let result = translate_glsl_es_to_120(
            "precision highp float;\nprecision highp float;varying highp vec4 c;void main(){gl_FragColor = c;}",
        );
        assert!(!result.contains("precision"));
        assert!(result.contains("varying vec4 c;void main(){gl_FragColor = c;}"));
    }

    #[test]
    fn translates_es_100_to_120_for_desktop() {
        let result = translate_glsl_es_to_120_desktop(
            "#extension GL_EXT_shadow_samplers : require\n// \u{901a}\u{5e38}\nprecision mediump float; uniform sampler2DShadow s;\nvarying highp vec4 c;\nvoid main() { gl_FragColor = vec4(shadow2DProjEXT(s, c)); }\n",
        );
        assert!(result.starts_with("#version 120\n"));
        assert!(result.is_ascii());
        assert!(!result.contains("GL_EXT_shadow_samplers"));
        assert!(result.contains("#define shadow2DProjEXT(s, c) shadow2DProj(s, c).r\n"));
        assert!(result.contains("uniform sampler2DShadow s;"));
        assert!(!result.contains("highp"));
    }

    #[test]
    fn translates_es_100_to_330_core() {
        let vertex = translate_glsl_es_100_to_330(
            "attribute highp vec4 a_position;\nvarying mediump vec2 v_uv;\nvoid main() { v_uv = a_position.xy; gl_Position = a_position; }\n",
            true,
        );
        assert!(vertex.starts_with("#version 330 core\n"));
        assert!(vertex.contains("#define attribute in\n"));
        assert!(vertex.contains("#define varying out\n"));
        assert!(!vertex.contains("highp"));

        let fragment = translate_glsl_es_100_to_330(
            "#extension GL_EXT_shadow_samplers : require\n// \u{901a}\u{5e38}\nprecision mediump float;\nuniform sampler2D texture;\nuniform sampler2DShadow s;\nvarying vec4 c;\nvoid main() { gl_FragColor = texture2D(texture, c.xy) * shadow2DProjEXT(s, c); }\n",
            false,
        );
        assert!(fragment.is_ascii());
        assert!(!fragment.contains("GL_EXT_shadow_samplers"));
        assert!(fragment.contains("out vec4 PomeHLE_FragColor;\n"));
        assert!(fragment.contains("uniform sampler2D PomeHLE_texture;"));
        assert!(fragment.contains("texture2D(PomeHLE_texture, c.xy)"));
        assert!(fragment.contains("#define shadow2DProjEXT textureProj\n"));
        // Directives come before any declarations.
        let first_declaration = fragment.find("uniform").unwrap();
        assert!(fragment.find("#define varying in").unwrap() < first_declaration);
    }

    #[test]
    fn patches_shadow_sampler_extension_by_shader_stage() {
        let src = "#version 100\n#  extension GL_EXT_shadow_samplers : require\nvoid main() {}\n";
        let vertex = patch_shadow_samplers_extension(src, true, false);
        assert!(!vertex.contains("GL_EXT_shadow_samplers"));
        assert_eq!(vertex, "#version 100\n\nvoid main() {}\n");

        let supported_fragment = patch_shadow_samplers_extension(src, false, true);
        assert!(supported_fragment.contains("#  extension GL_EXT_shadow_samplers : require"));
    }

    #[test]
    fn emulates_shadow_sampler_when_the_host_lacks_the_extension() {
        let src = "#version 100\n#define FRAGMENT\n#extension GL_EXT_shadow_samplers : require\nprecision highp float;\nuniform highp sampler2DShadow u_shadowMap;\nvoid main() { highp float result = shadow2DEXT(u_shadowMap, vec3(0.5)); gl_FragColor = vec4(result); }\n";
        let patched = patch_shadow_samplers_extension(src, false, false);
        assert!(!patched.contains("GL_EXT_shadow_samplers"));
        assert!(!patched.contains("sampler2DShadow"));
        assert!(patched.contains("uniform highp sampler2D u_shadowMap;"));
        assert!(patched.contains("PomeHLE_shadow2DEXT(u_shadowMap, vec3(0.5))"));
        assert!(patched.contains("step((c).z, texture2D(s, (c).xy).r)"));
        assert!(
            patched.find("#define PomeHLE_shadow2DEXT").unwrap() < patched.find("uniform").unwrap()
        );
        assert!(patched.starts_with("#version 100\n"));
    }

    #[test]
    fn emulates_shadow_samplers_in_vertex_shaders_too() {
        let src = "#extension GL_EXT_shadow_samplers : require\nuniform sampler2DShadow s;\nvarying vec4 c;\nvoid main() { gl_Position = c; }\n";
        let patched = patch_shadow_samplers_extension(src, true, false);
        assert!(!patched.contains("sampler2DShadow"));
        assert!(patched.contains("uniform sampler2D s;"));
        let fragment = "uniform sampler2DShadow s;\nvarying vec4 c;\nvoid main() { gl_FragColor = vec4(shadow2DProjEXT(s, c)); }\n";
        let patched = patch_shadow_samplers_extension(fragment, false, false);
        assert!(patched.contains("PomeHLE_shadow2DProjEXT(s, c)"));
        assert!(patched.contains("texture2DProj(s, c).r"));
    }

    #[test]
    fn rewrites_version_directive() {
        let src = "#version 100\nvoid main() {}\n";
        let out = translate_glsl_es_to_120(src);
        assert!(out.starts_with("#version 120\n"));
        assert!(out.contains("void main()"));
    }

    #[test]
    fn strips_precision_lines() {
        let src = "#version 100\nprecision mediump float;\nprecision highp int;\nvoid main(){}\n";
        let out = translate_glsl_es_to_120(src);
        assert!(!out.contains("precision mediump"));
        assert!(!out.contains("precision highp"));
    }

    #[test]
    fn strips_inline_qualifiers() {
        let src = "#version 100\nvarying lowp vec4 DestinationColor;\n";
        let out = translate_glsl_es_to_120(src);
        assert!(out.contains("varying vec4 DestinationColor;"));
        assert!(!out.contains("lowp"));
    }

    #[test]
    fn preserves_non_qualifier_identifiers() {
        let src = "#version 100\nuniform float highpassCutoff;\n";
        let out = translate_glsl_es_to_120(src);
        assert!(out.contains("highpassCutoff"));
    }

    #[test]
    fn hoists_extension_directives() {
        let src = "#version 100\nvoid foo() {}\n#extension GL_OES_standard_derivatives : enable\nvoid main(){}\n";
        let out = translate_glsl_es_to_120(src);
        // Extension should come right after #version, before any code
        let version_pos = out.find("#version 120").unwrap();
        let ext_pos = out.find("#extension GL_OES_standard_derivatives").unwrap();
        let foo_pos = out.find("void foo()").unwrap();
        assert!(ext_pos < foo_pos);
        assert!(ext_pos > version_pos);
    }

    #[test]
    fn strips_texture_lod_ext_extension_and_replaces_calls() {
        let src = "#version 100\n#extension GL_EXT_shader_texture_lod : enable\nvoid main(){ gl_FragColor = texture2DLodEXT(tex, uv, 0.0); }\n";
        let out = translate_glsl_es_to_120(src);
        assert!(!out.contains("GL_EXT_shader_texture_lod"));
        assert!(!out.contains("texture2DLodEXT"));
        assert!(out.contains("texture2DLod"));
    }

    #[test]
    fn rewrites_gl_es_macros_in_desktop_conditionals() {
        let src = "#if GL_ES\nvoid es_branch();\n#endif\n\
                   #if GL_ES && FOO\nvoid guarded();\n#endif\n\
                   #if FOO\nvoid other();\n#elif GL_ES\nvoid elif_branch();\n#endif\n";
        let out = translate_glsl_es_to_120_desktop(src);
        assert!(out.contains("#if 1\n"), "{out}");
        assert!(out.contains("#if 1 && FOO\n"), "{out}");
        assert!(out.contains("#elif 1\n"), "{out}");
        assert!(!out.contains("#if GL_ES"), "{out}");
        assert!(!out.contains("#elif GL_ES"), "{out}");
    }

    #[test]
    fn preserves_ifdef_and_defined_gl_es_in_desktop_conditionals() {
        let src = "#ifdef GL_ES\nvoid a();\n#endif\n\
                   #if defined(GL_ES)\nvoid b();\n#endif\n\
                   #if defined GL_FRAGMENT_PRECISION_HIGH\nvoid c();\n#endif\n\
                   #if GL_FRAGMENT_PRECISION_HIGH\nvoid d();\n#endif\n";
        let out = translate_glsl_es_to_120_desktop(src);
        // Existence checks keep the original macro name.
        assert!(out.contains("#ifdef GL_ES"), "{out}");
        assert!(out.contains("#if defined(GL_ES)"), "{out}");
        assert!(
            out.contains("#if defined GL_FRAGMENT_PRECISION_HIGH"),
            "{out}"
        );
        // A bare `GL_FRAGMENT_PRECISION_HIGH` becomes `1`.
        assert!(out.contains("#if 1\nvoid d();"), "{out}");
        assert!(!out.contains("#if GL_FRAGMENT_PRECISION_HIGH"), "{out}");
    }
}
