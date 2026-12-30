const $ = (selector) => document.querySelector(selector);
const all = (selector) => document.querySelectorAll(selector);

function navigation() {
  const menu = $("#menu");
  const nav = $("#nav");
  const links = [...nav.querySelectorAll('a[href^="#"]')];
  function toggle(open) {
    menu.setAttribute("aria-expanded", open);
    nav.classList.toggle("open", open);
    menu.querySelector("use").setAttribute("href", open ? "#close" : "#menu-lines");
  }
  menu.onclick = () => toggle(!nav.classList.contains("open"));
  document.addEventListener("click", event => {
    if (!menu.contains(event.target)) toggle(false);
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" && nav.classList.contains("open")) {
      toggle(false);
      menu.focus();
    }
  });
  function markSection() {
    const bottom = scrollY + innerHeight >= document.documentElement.scrollHeight - 2;
    const active = bottom ? links.at(-1) : links.findLast(link => $(link.hash).getBoundingClientRect().top <= 100);
    for (const link of links) {
      if (link === active) link.setAttribute("aria-current", "location");
      else link.removeAttribute("aria-current");
    }
  }
  window.addEventListener("scroll", markSection, { passive: true });
  window.addEventListener("resize", markSection);
  markSection();
  const revealChecksum = () => { if (location.hash === "#verify") $("#verify").open = true; };
  $(".meta").onclick = () => { $("#verify").open = true; };
  window.addEventListener("hashchange", revealChecksum);
  revealChecksum();

  if ("IntersectionObserver" in window) {
    const observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        entry.target.classList.add("enter");
        observer.unobserve(entry.target);
      }
    });
    for (const section of all(".split > :last-child")) observer.observe(section);
  }
}

// Each self-hosted community handles its own credentials.
function communityLinks() {
  const dialog = $("#access");
  const titles = { login: "登录社区", register: "注册社区账号", web: "打开网页版" };
  const error = $("#access [role=alert]");
  for (const button of all("[data-access]")) {
    button.onclick = () => {
      dialog.dataset.mode = button.dataset.access;
      $("#access-title").textContent = titles[button.dataset.access];
      error.textContent = "";
      dialog.showModal();
    };
  }
  for (const button of all(".dismiss, dialog a")) {
    button.onclick = () => button.closest("dialog").close();
  }
  $("#access form").onsubmit = event => {
    event.preventDefault();
    const address = $("#address").value.trim();
    try {
      const url = new URL(address.includes("://") ? address : "https://" + address);
      if (!["https:", "http:"].includes(url.protocol) || url.username || url.password) throw new Error();
      if (dialog.dataset.mode === "register") url.searchParams.set("register", "1");
      else url.searchParams.delete("register");
      location.assign(url.href);
    } catch {
      error.textContent = "请输入完整的 HTTP 或 HTTPS 社区网址。";
    }
  };
  $("#copy-command").onclick = async () => {
    const status = $("#copy-command span");
    try {
      await navigator.clipboard.writeText($(".terminal code").textContent);
      status.textContent = "已复制";
    } catch {
      status.textContent = "请选中下方命令复制";
    }
    setTimeout(() => { status.textContent = ""; }, 2400);
  };
}

function noiseDemo() {
  const switches = all(".noise");
  for (const button of switches) {
    button.onclick = () => {
      const enabled = button.getAttribute("aria-checked") !== "true";
      for (const control of switches) control.setAttribute("aria-checked", enabled);
      $("#noise-state").textContent = enabled ? "降噪已开启" : "降噪已关闭";
      if (button.closest(".preview")) notify($("#noise-state").textContent);
    };
  }
  for (let i = 0; i < 93; i++) {
    const bar = document.createElement("span");
    const amplitude = Math.abs(Math.sin(i * .12) * Math.cos(i * .29));
    const level = 5 + 92 * amplitude ** 1.5 * (.7 + .3 * Math.cos(i * 4));
    bar.style.setProperty("--level", level + "%");
    bar.style.setProperty("--raw", (level + 38 * Math.abs(Math.sin(i * 3.7))) + "%");
    $(".waveform").append(bar);
  }
  $("#audio-settings").onclick = () => {
    location.hash = "features";
    $(".audio-panel button").focus({ preventScroll: true });
  };
}

let feedbackTimer;
function notify(text) {
  clearTimeout(feedbackTimer);
  $("#feedback").textContent = text;
  feedbackTimer = setTimeout(() => { $("#feedback").textContent = ""; }, 1800);
}

function preview() {
  const preview = $(".preview");
  const sidebar = $(".sidebar");
  const chat = $(".chat");
  const toggleChat = $("#show-chat");
  const room = $("#lobby");
  const mic = $("#microphone");
  const members = [...all(".members div")];
  const history = {
    lobby: [
      [0, "20:41", "这张是在哪儿拍的？"],
      [3, "20:42", "马特洪峰，日出时拍的。"],
      [1, "20:42", "山顶那抹金色真好看。"],
      [2, "20:43", "发一张原图到摄影频道吧。"],
    ],
    daily: [[1, "16:32", "周六去北山看日出吗？"], [2, "16:33", "好啊，我带咖啡。"], [0, "16:34", "五点半东门见。"]],
    photos: [[3, "20:44", "刚才那张原图，给大家做壁纸。", true], [0, "20:45", "收到，已经换上了！"], [1, "20:46", "等你下一组。"]],
    games: [[2, "19:58", "缺一个人，有人来吗？"], [0, "20:00", "算我一个。"], [1, "20:01", "语音大厅见！"]],
  };
  let joined = true;
  let active = room;
  let compact;
  const channelKey = () => active.dataset.chat || "lobby";

  function drawer(open) {
    sidebar.classList.toggle("open", open);
    $("#channels").setAttribute("aria-expanded", open);
    $(".stage").inert = open;
    if (open) $("#collapse").focus();
  }
  $("#channels").onclick = () => drawer(true);
  $("#collapse").onclick = () => { drawer(false); $("#channels").focus(); };
  preview.addEventListener("keydown", event => {
    if (event.key === "Escape" && sidebar.classList.contains("open")) $("#collapse").click();
  });
  function showChat(open) {
    chat.hidden = !open;
    toggleChat.setAttribute("aria-expanded", open);
  }
  function renderMessage([index, time, text, photo]) {
    const node = $("#message").content.firstElementChild.cloneNode(true);
    node.querySelector("strong").textContent = members[index].textContent.trim();
    node.querySelector("i").className = members[index].querySelector("i").className;
    node.querySelector("time").textContent = time;
    node.querySelector("p").textContent = text;
    if (photo) {
      const thumbnail = document.createElement("button");
      thumbnail.className = "thumbnail";
      thumbnail.append($(".shared img").cloneNode());
      thumbnail.onclick = () => $("#photo").showModal();
      node.append(thumbnail);
    }
    $(".messages").append(node);
  }
  function selectChannel(channel) {
    active = channel;
    const voice = active === room;
    for (const button of all(".channels button")) button.setAttribute("aria-pressed", active === button);
    $(".stage").classList.toggle("text-only", !voice);
    $(".room-header strong span").textContent = channel.textContent.trim();
    $(".room-header strong use").setAttribute("href", voice ? "#speaker" : "#hash");
    $(".call").hidden = !voice || !joined;
    $(".disconnected").hidden = !voice || joined;
    $("#count").hidden = toggleChat.hidden = !voice || !joined;
    $(".connected").hidden = $("#my-row").hidden = $(".activity").hidden = !joined;
    $(".chat .back").hidden = voice;
    $("#feedback").textContent = "";
    showChat(!voice || (joined && !compact));
    $(".composer input").value = "";
    $(".messages").replaceChildren();
    history[channelKey()].forEach(renderMessage);
    if (sidebar.classList.contains("open")) $("#collapse").click();
  }
  for (const channel of all(".channels button")) channel.onclick = () => selectChannel(channel);
  $(".chat .back").onclick = () => { selectChannel(room); (compact ? $("#channels") : room).focus(); };
  toggleChat.onclick = () => showChat(chat.hidden);
  $("#close-chat").onclick = () => { showChat(false); toggleChat.focus(); };
  $(".composer").onsubmit = event => {
    event.preventDefault();
    const input = $(".composer input");
    if (!input.value.trim()) return;
    const now = new Date().toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false });
    const entry = [3, now, input.value.trim()];
    history[channelKey()].push(entry);
    renderMessage(entry);
    $(".messages").scrollTop = $(".messages").scrollHeight;
    input.value = "";
  };

  function toggle(button) {
    const enabled = button.getAttribute("aria-pressed") !== "true";
    button.setAttribute("aria-pressed", enabled);
    return enabled;
  }
  mic.onclick = () => {
    const on = toggle(mic);
    for (const icon of all("#microphone use, .members div:last-child use")) {
      icon.setAttribute("href", on ? "#mic" : "#mic-off");
    }
    $(".members div:last-child svg").setAttribute("aria-label", on ? "开麦中" : "已静音");
    notify(on ? "已开麦" : "已关麦");
  };
  $("#listen").onclick = () => notify(toggle($("#listen")) ? "接收声音" : "已关闭声音");
  function share(enabled) {
    $("#screen").setAttribute("aria-pressed", enabled);
    $(".shared").hidden = $("#my-row svg").hidden = !enabled;
  }
  $("#screen").onclick = () => share($(".shared").hidden);
  $("#expand-photo").onclick = () => $("#photo").showModal();
  $("#leave").onclick = () => {
    joined = false;
    share(false);
    selectChannel(room);
    $(".disconnected .back").focus();
  };
  $(".disconnected .back").onclick = () => {
    joined = true;
    selectChannel(room);
    mic.focus();
  };
  function resize() {
    const narrow = preview.clientWidth <= 940;
    if (compact !== narrow && active === room) showChat(joined && !narrow);
    compact = narrow;
    if (preview.clientWidth > 660) drawer(false);
  }
  resize();
  selectChannel(room);
  new ResizeObserver(resize).observe(preview);
}

navigation();
communityLinks();
noiseDemo();
preview();
