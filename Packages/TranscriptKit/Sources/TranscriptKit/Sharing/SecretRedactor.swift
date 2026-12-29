import Foundation

/// Masks secrets in a transcript before it leaves the Mac, and rewrites the
/// sender's absolute paths to tokens.
///
/// Agent transcripts are full of credentials: `env` output, `.env` reads,
/// `curl -H "Authorization: …"`. Every match becomes `[REDACTED:<rule>]` and
/// the share goes ahead (spec Q21); the counts and masked context go to the
/// share sheet's review list.
///
/// Pattern-based, so it is a net with holes, not a guarantee — a secret with
/// no recognisable shape and no matching environment variable passes. Images
/// are not scanned (spec D7).
public struct SecretRedactor: Sendable {
    public struct Hit: Sendable, Equatable, Identifiable {
        public let id: Int
        public let rule: String
        /// Index into the entries passed to ``redact(_:)``.
        public let entryIndex: Int
        /// About 40 characters either side, already masked.
        public let context: String
    }

    public struct Result: Sendable {
        public let entries: [CanonicalEntry]
        public let hits: [Hit]

        /// Rule id → count, for the manifest.
        public var counts: [String: Int] {
            hits.reduce(into: [:]) { $0[$1.rule, default: 0] += 1 }
        }
    }

    struct Rule: @unchecked Sendable {
        let id: String
        let regex: NSRegularExpression
        /// Capture group holding the secret; 0 masks the whole match.
        let group: Int
    }

    /// Applied in order; a masked span is never rescanned, because the
    /// replacement contains no character any later rule matches on.
    static let patternRules: [Rule] = [
        rule("private-key", #"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----"#),
        rule("aws-access-key", #"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"#),
        rule("github-token", #"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})\b"#),
        rule("anthropic-key", #"\bsk-ant-[A-Za-z0-9_-]{20,}"#),
        rule("openai-key", #"\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}"#),
        rule("slack-token", #"\bxox[abposr]-[A-Za-z0-9-]{10,}"#),
        rule("stripe-key", #"\b(?:sk|rk)_live_[A-Za-z0-9]{20,}"#),
        rule("google-api-key", #"\bAIza[0-9A-Za-z_-]{35}\b"#),
        rule("jwt", #"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}"#),
        rule("url-credentials", #"[A-Za-z][A-Za-z0-9+.-]*://([^/\s:@"']+:[^/\s@"']+)@"#, group: 1),
        rule(
            "env-assignment",
            #"(?m)^[ \t]*(?:export[ \t]+)?[A-Za-z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_KEY|APIKEY|PRIVATE_KEY|ACCESS_KEY)[A-Za-z0-9_]*[ \t]*[=:][ \t]*["']?([^\s"'\\\[][^\s"'\\]{3,})"#,
            group: 1
        ),
    ]

    /// Environment variable names whose values are treated as secrets when
    /// they appear verbatim anywhere in the transcript.
    static let sensitiveNameFragments = ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "PRIVATE_KEY", "ACCESS_KEY"]

    private let knownValues: [String]
    private let worktreePath: String?
    private let homePath: String?

    /// - Parameters:
    ///   - environment: the sender's environment; values of variables whose
    ///     names look sensitive and that are at least 12 characters long are
    ///     masked wherever they appear (`known-env-value`).
    ///   - worktreePath: rewritten to ``SharePackage/worktreeToken``.
    ///   - homePath: rewritten to ``SharePackage/homeToken``.
    public init(environment: [String: String] = [:], worktreePath: String? = nil, homePath: String? = nil) {
        knownValues = environment
            .filter { name, value in
                value.count >= 12 && Self.sensitiveNameFragments.contains { name.uppercased().contains($0) }
            }
            .map(\.value)
            // Longest first, so a value that contains another is masked whole.
            .sorted { $0.count > $1.count }
        self.worktreePath = worktreePath.map(Self.trimmingTrailingSlash)
        self.homePath = homePath.map(Self.trimmingTrailingSlash)
    }

    public func redact(_ entries: [CanonicalEntry]) -> Result {
        var hits: [Hit] = []
        let redacted = entries.enumerated().map { index, entry in
            entry.mapStrings { text in
                let (masked, found) = redactSecrets(in: text)
                for (rule, context) in found {
                    hits.append(Hit(id: hits.count, rule: rule, entryIndex: index, context: context))
                }
                return replacingPaths(in: masked)
            }
        }
        return Result(entries: redacted, hits: hits)
    }

    /// Secrets only, no path tokens — for the manifest's goal text and other
    /// free-standing strings.
    public func redactSecrets(in text: String) -> (text: String, hits: [(rule: String, context: String)]) {
        var text = text
        var hits: [(String, String)] = []

        for value in knownValues where text.contains(value) {
            let replacement = Self.placeholder("known-env-value")
            var searchStart = text.startIndex
            while let range = text.range(of: value, range: searchStart..<text.endIndex) {
                text.replaceSubrange(range, with: replacement)
                hits.append(("known-env-value", Self.context(in: text, around: range.lowerBound, length: replacement.count)))
                searchStart = text.index(range.lowerBound, offsetBy: replacement.count)
            }
        }

        for rule in Self.patternRules {
            let ns = text as NSString
            let matches = rule.regex.matches(in: text, range: NSRange(location: 0, length: ns.length))
            guard !matches.isEmpty else { continue }
            let mutable = NSMutableString(string: text)
            // Back to front, so earlier ranges stay valid.
            var replaced: [NSRange] = []
            for match in matches.reversed() {
                let range = match.range(at: rule.group)
                guard range.location != NSNotFound else { continue }
                let replacement = Self.placeholder(rule.id)
                mutable.replaceCharacters(in: range, with: replacement)
                replaced.append(NSRange(location: range.location, length: (replacement as NSString).length))
            }
            text = mutable as String
            // Contexts after every replacement, so each shows only masked text.
            for range in replaced.reversed() {
                let index = String.Index(utf16Offset: range.location, in: text)
                hits.append((rule.id, Self.context(in: text, around: index, length: range.length)))
            }
        }
        return (text, hits)
    }

    /// The sender's worktree first — it usually lives inside home, and the
    /// longer prefix must win. Also matches the JSON-escaped spelling
    /// (`\/Users\/…`) that `JSONSerialization` writes into tool inputs.
    func replacingPaths(in text: String) -> String {
        var text = text
        for (path, token) in [(worktreePath, SharePackage.worktreeToken), (homePath, SharePackage.homeToken)] {
            guard let path, !path.isEmpty else { continue }
            text = text.replacingOccurrences(of: path, with: token)
            text = text.replacingOccurrences(of: path.replacingOccurrences(of: "/", with: "\\/"), with: token)
        }
        return text
    }

    /// The import side: `<worktree>` becomes the recipient's worktree path.
    /// `<home>` is deliberately left as is.
    public static func resolvingWorktreeToken(in entries: [CanonicalEntry], worktreePath: String) -> [CanonicalEntry] {
        let path = trimmingTrailingSlash(worktreePath)
        return entries.map { $0.mapStrings { $0.replacingOccurrences(of: SharePackage.worktreeToken, with: path) } }
    }

    private static func placeholder(_ rule: String) -> String { "[REDACTED:\(rule)]" }

    private static func context(in text: String, around index: String.Index, length: Int) -> String {
        var start = text.index(index, offsetBy: -40, limitedBy: text.startIndex) ?? text.startIndex
        let afterMask = text.index(index, offsetBy: length, limitedBy: text.endIndex) ?? text.endIndex
        var end = text.index(afterMask, offsetBy: 40, limitedBy: text.endIndex) ?? text.endIndex
        // Cut at word boundaries, so the snippet doesn't start or end mid-word.
        if start > text.startIndex, let space = text[start..<index].firstIndex(where: \.isWhitespace) {
            start = text.index(after: space)
        }
        if end < text.endIndex, let space = text[afterMask..<end].lastIndex(where: \.isWhitespace) {
            end = space
        }
        let snippet = text[start..<end]
            .split(whereSeparator: \.isNewline).joined(separator: " ")
            .trimmingCharacters(in: .whitespaces)
        return (start > text.startIndex ? "…" : "") + snippet + (end < text.endIndex ? "…" : "")
    }

    private static func trimmingTrailingSlash(_ path: String) -> String {
        path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
    }

    private static func rule(_ id: String, _ pattern: String, group: Int = 0) -> Rule {
        // A pattern that fails to compile is a programming error caught by
        // the redactor's own tests, not a runtime condition.
        // swiftlint:disable:next force_try
        Rule(id: id, regex: try! NSRegularExpression(pattern: pattern), group: group)
    }
}
