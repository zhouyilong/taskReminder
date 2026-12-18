// 微盘分享页（v3.2.23）：读取 /api/v1/shares/{code}，有提取码时先换取令牌，再浏览与下载。
// 页面地址为 <base>/s/<code>，接口用相对地址，经反向代理挂在子路径下时同样可用。
// 所有用户内容只经 textContent 写入，不拼接 HTML。
(function () {
  "use strict";

  var code = decodeURIComponent(location.pathname.split("/").filter(Boolean).pop() || "");
  var api = new URL("../api/v1/shares/" + encodeURIComponent(code), location.href).href;
  var storeKey = "drive-share:" + code;
  var ICONS = {
    folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
    file: "M7 3h7l5 5v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM14 3v5h5",
    image: "M5 4h14a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4 16l5-5 4 4 2-2 5 5M15 9h.01"
  };

  var state = { info: null, nodes: [], token: "", folder: null };
  var $ = function (id) {
    return document.getElementById(id);
  };

  function show(id) {
    ["loading", "message", "unlock", "content"].forEach(function (name) {
      $(name).hidden = name !== id;
    });
  }

  function message(title, text) {
    $("message-title").textContent = title;
    $("message-text").textContent = text || "";
    show("message");
  }

  function readToken() {
    try {
      return sessionStorage.getItem(storeKey) || "";
    } catch (e) {
      return "";
    }
  }

  function saveToken(token) {
    try {
      if (token) sessionStorage.setItem(storeKey, token);
      else sessionStorage.removeItem(storeKey);
    } catch (e) {
      /* 隐私模式下不能存，只是每次都要输入 */
    }
  }

  function request(method, path, body) {
    var init = { method: method, headers: {}, credentials: "omit", cache: "no-store" };
    if (body) {
      init.headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body);
    }
    return fetch(api + path, init).then(function (response) {
      return response
        .json()
        .catch(function () {
          return null;
        })
        .then(function (data) {
          if (response.ok) return data;
          var error = new Error((data && (data.message || data.error)) || "请求失败（" + response.status + "）");
          error.status = response.status;
          throw error;
        });
    });
  }

  function formatSize(bytes) {
    if (bytes < 1024) return bytes + " B";
    var units = ["KB", "MB", "GB"];
    var value = bytes / 1024;
    var index = 0;
    while (value >= 1024 && index < units.length - 1) {
      value /= 1024;
      index += 1;
    }
    return (value >= 100 ? value.toFixed(0) : value.toFixed(1)) + " " + units[index];
  }

  function pad(n) {
    return n < 10 ? "0" + n : String(n);
  }

  function formatTime(iso) {
    var d = new Date(iso);
    if (isNaN(d.getTime())) return "";
    return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) + " " + pad(d.getHours()) + ":" + pad(d.getMinutes());
  }

  function expiryText(info) {
    if (!info.expiresAt) return "永久有效";
    // 与桌面端 share.ts::expiryText 一致：不足整数的向上取整。
    var left = new Date(info.expiresAt).getTime() - Date.now();
    if (left <= 0) return "已过期";
    if (left > 86400000) return Math.ceil(left / 86400000) + " 天后过期";
    return Math.ceil(left / 3600000) + " 小时后过期";
  }

  function metaText(info) {
    return info.sharerName + " 分享于 " + formatTime(info.createdAt) + " · " + expiryText(info);
  }

  function svg(path) {
    var ns = "http://www.w3.org/2000/svg";
    var el = document.createElementNS(ns, "svg");
    el.setAttribute("viewBox", "0 0 24 24");
    el.setAttribute("aria-hidden", "true");
    var p = document.createElementNS(ns, "path");
    p.setAttribute("d", path);
    el.appendChild(p);
    return el;
  }

  function fileUrl(node, thumbnail) {
    var params = new URLSearchParams();
    if (state.token) params.set("t", state.token);
    if (thumbnail) params.set("thumbnail", "true");
    var query = params.toString();
    return api + "/nodes/" + encodeURIComponent(node.id) + "/file" + (query ? "?" + query : "");
  }

  function isImage(node) {
    return node.kind === "file" && node.sha256 && /^image\//.test(node.mime || "");
  }

  function byId(id) {
    for (var i = 0; i < state.nodes.length; i++) if (state.nodes[i].id === id) return state.nodes[i];
    return null;
  }

  function path(id) {
    var list = [];
    var guard = 0;
    var node = id ? byId(id) : null;
    while (node && guard++ < 20) {
      list.unshift(node);
      node = node.parentId ? byId(node.parentId) : null;
    }
    return list;
  }

  function renderCrumbs() {
    var nav = $("crumbs");
    nav.textContent = "";
    var items = [{ id: null, name: "全部文件" }].concat(path(state.folder));
    items.forEach(function (item, index) {
      if (index) {
        var sep = document.createElement("span");
        sep.textContent = "›";
        sep.setAttribute("aria-hidden", "true");
        nav.appendChild(sep);
      }
      var button = document.createElement("button");
      button.type = "button";
      button.textContent = item.name;
      button.disabled = index === items.length - 1;
      button.addEventListener("click", function () {
        openFolder(item.id);
      });
      nav.appendChild(button);
    });
  }

  function renderList() {
    var list = $("list");
    list.textContent = "";
    var rows = state.nodes
      .filter(function (node) {
        return (node.parentId || null) === state.folder;
      })
      .sort(function (a, b) {
        if (a.kind !== b.kind) return a.kind === "folder" ? -1 : 1;
        return a.name.localeCompare(b.name, "zh-CN", { numeric: true });
      });
    $("empty").hidden = rows.length > 0;
    rows.forEach(function (node) {
      var li = document.createElement("li");
      li.className = "item";
      var main = document.createElement("button");
      main.type = "button";
      main.className = "item-main";
      var icon = document.createElement("span");
      icon.className = "icon" + (node.kind === "folder" ? " is-folder" : "");
      if (isImage(node) && node.thumbnailSha256) {
        var img = document.createElement("img");
        img.loading = "lazy";
        img.alt = "";
        img.src = fileUrl(node, true);
        icon.appendChild(img);
      } else {
        icon.appendChild(svg(node.kind === "folder" ? ICONS.folder : isImage(node) ? ICONS.image : ICONS.file));
      }
      var text = document.createElement("span");
      text.className = "item-text";
      var name = document.createElement("span");
      name.className = "item-name";
      name.textContent = node.name;
      name.title = node.name;
      var meta = document.createElement("span");
      meta.className = "item-meta";
      if (node.kind === "folder") {
        var count = state.nodes.filter(function (child) {
          return child.parentId === node.id;
        }).length;
        meta.textContent = count + " 项 · " + formatTime(node.updatedAt);
      } else {
        meta.textContent = (node.sha256 ? formatSize(node.size) : "已被清理") + " · " + formatTime(node.updatedAt);
      }
      text.appendChild(name);
      text.appendChild(meta);
      main.appendChild(icon);
      main.appendChild(text);
      main.addEventListener("click", function () {
        if (node.kind === "folder") openFolder(node.id);
        else if (isImage(node)) preview(node);
        else if (node.sha256) location.href = fileUrl(node, false);
      });
      li.appendChild(main);
      if (node.kind === "file" && node.sha256) {
        var link = document.createElement("a");
        link.className = "button is-small ghost";
        link.href = fileUrl(node, false);
        link.setAttribute("download", node.name);
        link.textContent = "下载";
        li.appendChild(link);
      }
      list.appendChild(li);
    });
  }

  function render() {
    $("content-title").textContent = state.info.title;
    $("content-meta").textContent = metaText(state.info);
    renderCrumbs();
    renderList();
    show("content");
  }

  function openFolder(id) {
    var target = id ? "#f=" + encodeURIComponent(id) : "#";
    if (location.hash !== target && !(target === "#" && !location.hash)) location.hash = target;
    else syncFolder();
  }

  function syncFolder() {
    var match = /^#f=(.+)$/.exec(location.hash);
    var id = match ? decodeURIComponent(match[1]) : null;
    var node = id ? byId(id) : null;
    state.folder = node && node.kind === "folder" ? node.id : null;
    if (state.info) render();
  }

  function preview(node) {
    $("viewer-image").src = fileUrl(node, false);
    $("viewer-image").alt = node.name;
    $("viewer-download").href = fileUrl(node, false);
    $("viewer-download").setAttribute("download", node.name);
    $("viewer").hidden = false;
  }

  function closePreview() {
    $("viewer").hidden = true;
    $("viewer-image").removeAttribute("src");
  }

  function failed(error) {
    if (error.status === 404) message("分享不存在", "链接错误，或分享人已取消分享。");
    else if (error.status === 410) message("分享已失效", error.message);
    else if (error.status === 429) message("访问太频繁", error.message);
    else message("打开失败", error.message);
  }

  function loadNodes() {
    var query = state.token ? "?t=" + encodeURIComponent(state.token) : "";
    return request("GET", "/nodes" + query).then(function (content) {
      state.info = content.info;
      state.nodes = content.nodes || [];
      state.token = content.token || state.token;
      if (state.info.needsPassword) saveToken(state.token);
      syncFolder();
    });
  }

  function showUnlock(error) {
    $("unlock-title").textContent = state.info.title;
    $("unlock-meta").textContent = metaText(state.info);
    $("unlock-error").hidden = !error;
    $("unlock-error").textContent = error || "";
    show("unlock");
    $("password").focus();
  }

  function unlock(password) {
    return request("POST", "/unlock", { password: password })
      .then(function (result) {
        state.token = result.token;
        return loadNodes();
      })
      .catch(function (error) {
        if (error.status === 403 || error.status === 429) showUnlock(error.message);
        else failed(error);
      });
  }

  function start() {
    var params = new URLSearchParams(location.search);
    var pwd = params.get("pwd") || "";
    if (pwd) {
      // 提取码只用一次，不留在地址栏里。
      params.delete("pwd");
      var rest = params.toString();
      history.replaceState(null, "", location.pathname + (rest ? "?" + rest : "") + location.hash);
    }
    request("GET", "")
      .then(function (info) {
        state.info = info;
        if (info.status === "expired") return message("分享已过期", info.title + " · " + info.sharerName + " 分享");
        if (info.status !== "active") return message("分享已失效", "文件已被删除，或分享人已不能访问。");
        if (!info.needsPassword) return loadNodes().catch(failed);
        state.token = readToken();
        if (pwd) return unlock(pwd);
        if (!state.token) return showUnlock("");
        return loadNodes().catch(function (error) {
          state.token = "";
          saveToken("");
          if (error.status === 403) showUnlock("");
          else failed(error);
        });
      })
      .catch(failed);
  }

  $("unlock-form").addEventListener("submit", function (event) {
    event.preventDefault();
    var value = $("password").value.trim();
    if (value) unlock(value);
  });
  $("viewer-close").addEventListener("click", closePreview);
  $("viewer").addEventListener("click", function (event) {
    if (event.target === $("viewer")) closePreview();
  });
  document.addEventListener("keydown", function (event) {
    if (event.key === "Escape") closePreview();
  });
  window.addEventListener("hashchange", syncFolder);
  start();
})();
