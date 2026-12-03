// The Rust engine writes its messages in English. This table recognises them and shows
// them in the chosen language; an unknown message is shown as is (in English).
const Engine = (() => {
  // [regular expression, translation key, names of the captured values...]
  const RULES = [
    // Tool status
    [/^Not installed$/, "r.missing"],
    [/^Present but unusable$/, "r.unusable"],
    [/^ffprobe is missing$/, "r.noprobe"],
    [/^Too old: version (\S+) minimum$/, "r.old", "v"],
    [/^Installed$/, "r.installed"],
    [/^Version (\S+) available$/, "r.available", "v"],
    [/^A version that starts faster is available$/, "r.faster"],
    [/^Up to date$/, "r.uptodate"],
    [/^Update could not be checked( \(network\))?$/, "r.unverifiable"],
    [/^Another build is available$/, "r.otherbuild"],
    [/^Installed less than 30 days ago$/, "r.recent"],
    [/^Up to date according to the local APT list$/, "r.aptOk"],
    [/^APT version available: (.+)$/, "r.aptNew", "v"],
    [/^APT update could not be checked$/, "r.aptUnknown"],
    [/^Homebrew update available$/, "r.brewNew"],
    [/^Up to date according to Homebrew$/, "r.brewOk"],
    [/^Already installed on this PC: kept$/, "r.kept"],
    [/^Update postponed$/, "tools.postponed"],
    // Installation steps
    [/^Preparing…$/, "tools.prepare"],
    [/^(.+): new attempt \((\d+)\/(\d+)\)…$/s, "p.retry", "x", "n", "m"],
    [/^(.+): verifying…$/s, "p.verify", "x"],
    [/^(.+): extracting…$/s, "p.extract", "x"],
    [/^(.+): installing…$/s, "p.install", "x"],
    [/^(.+): searching…$/s, "p.search", "x"],
    [/^Final check…$/, "p.final"],
    [/^Updating the package list…$/, "p.aptUpdate"],
    [/^Installing with the package manager…$/, "p.pkg"],
    [/^Preparing the installation…$/, "p.pkgPrep"],
    [/^Downloading packages$/, "p.pkgDownload"],
    [/^Installing packages$/, "p.pkgInstall"],
    [/^Waiting for the administrator password…$/, "p.password"],
    [/^Homebrew is updating FFmpeg…$/, "p.brew"],
    // Errors
    [/^Authorization refused: FFmpeg was not installed$/, "e.denied"],
    [/^Download failed \(curl is required\)\. (.*)$/s, "e.download", "d"],
    [/^Checksum of (.+) is wrong: file refused$/, "e.hash", "x"],
    [/^Checksum of (.+) not found: installation cancelled$/, "e.noHash", "x"],
    [/^The new (.+) does not start$/, "e.noStart", "x"],
    [/^Replacement failed \([^)]*\): (.*)$/s, "e.inUse", "d"],
    [/^(.+) is installed, but the PATH was not modified: (.*)$/s, "e.path", "x", "d"],
    [/^Pause the downloads \(or wait for them to finish\) before this installation$/, "e.pauseFirst"],
    [/^A tool is being installed: try again in a moment$/, "e.busy"],
    [/^Missing tool: (\S+)\. Run the tools check again\.$/, "e.missingTool", "x"],
    [/^The analysis took too long\. Check the connection, then try again\.$/, "e.timeout"],
    [/^The destination folder does not exist$/, "e.noFolder"],
    [/^Folder not found$/, "e.folderNotFound"],
    [/^This download is already running$/, "e.already"],
    [/^Too many files have this name$/, "e.tooMany"],
    [/^Could not save the file: (.*)$/s, "e.save", "d"],
    [/^Could not start yt-dlp: (.*)$/s, "e.launch", "d"],
    [/^pkexec was not found\. In a terminal, as administrator: (.*)$/s, "e.pkexec", "d"],
    [/^The link must start with http:\/\/ or https:\/\/$/, "msg.badUrl"],
    [/^Analysis cancelled\.?$/, "msg.cancelled"],
  ];

  /** "ffmpeg (file 1/2)" -> the same, in the chosen language */
  function label(text) {
    return String(text).replace(/\(file (\d+)\/(\d+)\)/, (_, a, b) => `(${t("p.file", { a, b })})`);
  }

  /** Translated text, or null if the message is not known */
  function match(text) {
    const source = String(text ?? "").trim();
    for (const [pattern, key, ...names] of RULES) {
      const found = pattern.exec(source);
      if (!found) continue;
      const params = {};
      names.forEach((name, index) => {
        const value = found[index + 1];
        // A tool name or a step keeps its readable form
        params[name] = name === "x" ? label(value) : value;
      });
      return t(key, params);
    }
    // "yt-dlp: <message>": the tool, then the translated message
    const tool = /^(yt-dlp|ffmpeg|deno): (.+)$/s.exec(source);
    if (tool) return `${tool[1]}: ${match(tool[2]) ?? tool[2]}`;
    return null;
  }

  return { match, text: (value) => match(value) ?? String(value ?? ""), label };
})();
