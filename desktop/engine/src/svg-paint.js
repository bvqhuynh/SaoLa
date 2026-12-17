// Servo 0.9 serializes inline SVGs without the surrounding document's CSS.
// Snapshot just the resolved paint for the detached image parser. media="not
// all" keeps the snapshot out of the page cascade on subsequent style reads.
(() => {
  "use strict";
  const ns = "http://www.w3.org/2000/svg";
  const shapes = "path,rect,circle,ellipse,line,polyline,polygon,text,tspan,stop";
  const marker = "data-saola-paint";
  const sheets = new WeakMap();
  const owned = new WeakSet();
  const dirty = new Map();
  let frame = 0;

  // Never put page selectors, arbitrary declarations or resource URLs in CSS.
  const color = /^(?:[a-z]+|#[0-9a-f]{3,8}|rgba?\([0-9., %/+-]+\))$/i;
  const localPaint = /^url\(#[a-z_][\w.-]*\)$/i;
  const length = /^(?:\d*\.?\d+)(?:px|%)?$/;
  const list = /^-?[0-9.]+(?:px|%)?(?:[ ,]+-?[0-9.]+(?:px|%)?)*$/;

  function paint(node, style, name) {
    let value = style.getPropertyValue(name);
    // The presentation attribute parser drops var() before the cascade.
    // Only recover simple color references when Stylo returned the initial paint.
    if (value === (name === "fill" ? "rgb(0, 0, 0)" : "none")) {
      const attr = node.getAttribute(name);
      const variable = attr && /^var\(\s*(--[\w-]+)\s*(?:,\s*([^()]+|rgba?\([^()]*\)))?\s*\)$/.exec(attr);
      if (variable) {
        value = style.getPropertyValue(variable[1]).trim() || (variable[2] || value).trim();
      }
    }
    if (value.toLowerCase() === "currentcolor") value = style.color;
    if (color.test(value)) return value;
    // A computed fragment reference may have expanded to a full URL. Only
    // mirror fragments on this document. Preserve external references as-is.
    const ref = /^url\(["']?([^#"'()]*)#([a-z_][\w.-]*)["']?\)$/i.exec(value);
    if (ref && (!ref[1] || ref[1] === document.URL.split("#")[0])) return "url(#" + ref[2] + ")";
    return "";
  }

  function declarations(node) {
    const style = getComputedStyle(node);
    let result = "";
    function set(name, value, valid) {
      if (value && valid.test(value)) result += name + ":" + value + " !important;";
    }
    if (node.localName === "stop") {
      // This release does not map stop attributes into computed style.
      // Keep explicit gradient endpoints when Stylo returns its defaults.
      const stop = paint(node, style, "stop-color");
      const opacity = style.getPropertyValue("stop-opacity");
      if (!node.hasAttribute("stop-color") || stop !== "rgb(0, 0, 0)") set("stop-color", stop, color);
      if (!node.hasAttribute("stop-opacity") || opacity !== "1") set("stop-opacity", opacity, length);
      return result;
    }
    const fill = paint(node, style, "fill");
    set("fill", fill, fill.startsWith("url(") ? localPaint : color);
    set("fill-opacity", style.fillOpacity, length);
    set("opacity", style.opacity, length);
    const stroke = paint(node, style, "stroke");
    set("stroke", stroke, stroke.startsWith("url(") ? localPaint : color);
    if (stroke && stroke !== "none") {
      set("stroke-width", style.strokeWidth, length);
      set("stroke-opacity", style.strokeOpacity, length);
      set("stroke-linecap", style.strokeLinecap, /^(butt|square|round)$/);
      set("stroke-linejoin", style.strokeLinejoin, /^(miter|round|bevel)$/);
      set("stroke-dasharray", style.strokeDasharray, list);
      set("stroke-dashoffset", style.strokeDashoffset, list);
    }
    return result;
  }

  function refresh(root, geometryChanged) {
    if (!root.isConnected) return;
    const groups = new Map();
    const updates = [];
    // Finish all reads before writing to avoid forcing layout per shape.
    for (const node of root.querySelectorAll(shapes)) {
      if (node.namespaceURI !== ns || node.closest("svg") !== root) continue;
      if (node.localName !== "stop" && node.closest("defs,symbol,pattern,marker,mask,clipPath")) continue;
      const current = node.getAttribute(marker);
      if (current !== null && !owned.has(node)) continue;
      const rule = declarations(node);
      if (!rule) continue;
      if (!groups.has(rule)) groups.set(rule, String(groups.size));
      const key = groups.get(rule);
      if (current !== key) updates.push([node, key]);
    }
    const old = sheets.get(root);
    if (!groups.size) {
      if (old && old.parentNode === root) old.remove();
      sheets.delete(root);
      return;
    }
    let css = "";
    for (const [rule, key] of groups) css += "[" + marker + '="' + key + '"]{' + rule + "}";
    if (old && old.parentNode === root && !geometryChanged && !updates.length && old.textContent === css) return;
    for (const [node, key] of updates) {
      node.setAttribute(marker, key);
      owned.add(node);
    }
    // A direct child mutation invalidates Servo's cached serialized image,
    // including when just the geometry inside a nested group changed.
    const sheet = document.createElementNS(ns, "style");
    sheet.setAttribute("media", "not all");
    sheet.textContent = css;
    if (old && old.parentNode === root) root.replaceChild(sheet, old);
    else root.appendChild(sheet);
    sheets.set(root, sheet);
  }

  function queue(root, geometry = false) {
    if (root.namespaceURI !== ns) return;
    dirty.set(root, geometry || dirty.get(root) || false);
    if (!frame) frame = requestAnimationFrame(flush);
  }

  function scan(parent) {
    if (parent.localName === "svg") queue(parent);
    for (const svg of parent.querySelectorAll("svg")) queue(svg);
  }

  function changes(records) {
    for (const record of records) {
      const target = record.target.nodeType === 1 ? record.target : record.target.parentElement;
      if (!target) continue;
      if (target.localName === "style" || target.localName === "link") {
        scan(document);
        continue;
      }
      // A nested SVG is also part of the outer SVG's serialized source.
      const svg = target.closest("svg");
      for (let root = svg; root; root = root.parentElement?.closest("svg")) queue(root, true);
      if (record.type === "attributes" && !svg) {
        scan(target);
      } else if (record.type === "childList") {
        for (const node of record.addedNodes) {
          if (node.nodeType !== 1) continue;
          if (node.localName === "style") scan(document);
          else scan(node);
        }
        for (const node of record.removedNodes) {
          if (node.localName === "style" || node.localName === "link") scan(document);
        }
      }
    }
  }

  const observer = new MutationObserver(changes);
  function listen() {
    observer.observe(document, {childList: true, attributes: true, characterData: true, subtree: true});
  }
  function flush() {
    changes(observer.takeRecords());
    observer.disconnect();
    frame = 0;
    try {
      for (const [svg, geometry] of dirty) refresh(svg, geometry);
    } finally {
      dirty.clear();
      listen();
    }
  }
  function start() {
    listen();
    scan(document);
    addEventListener("resize", () => scan(document));
    if (typeof matchMedia === "function") {
      matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => scan(document));
    }
    document.addEventListener("load", event => {
      if (event.target.localName === "link") scan(document);
    }, true);
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, {once: true});
  else start();
})();
