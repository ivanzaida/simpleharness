use lurq::app::App;
use lurq::core::WebWords;

use super::Words;

/// lurq has other places in its texts than ours, and fills them in itself.
const SITE: (&str, &str) = ("site", "{site}");
const TOOL: (&str, &str) = ("tool", "{tool}");

/// lurq has some words of its own for a language that nobody has given us these in.
pub fn is_in(app: &App, language: &str) -> bool {
  const ONE_OF_THEM: &str = "browser.web.ok";
  *app.i18n().t_ns(language, ONE_OF_THEM) != *ONE_OF_THEM
}

pub fn words(words: &Words) -> WebWords {
  WebWords {
    ok: words.t("browser.web.ok"),
    says: words.t_args("browser.web.says", [SITE]),
    page_says: words.t("browser.web.page_says"),
    no_more: words.t("browser.web.no_more"),
    leave_title: words.t("browser.web.leave_title"),
    leave_text: words.t("browser.web.leave_text"),
    leave: words.t("browser.web.leave"),
    stay: words.t("browser.web.stay"),
    sign_in_to: words.t_args("browser.web.sign_in_to", [SITE]),
    user: words.t("browser.web.user"),
    password: words.t("browser.web.password"),
    sign_in: words.t("browser.web.sign_in"),
    asks: words.t_args("browser.web.asks", [SITE]),
    allow: words.t("browser.web.allow"),
    block: words.t("browser.web.deny"),
    remember: words.t("browser.web.remember"),
    microphone: words.t("browser.web.microphone"),
    camera: words.t("browser.web.camera"),
    location: words.t("browser.web.location"),
    notifications: words.t("browser.web.notifications"),
    sensors: words.t("browser.web.sensors"),
    read_clipboard: words.t("browser.web.read_clipboard"),
    many_downloads: words.t("browser.web.many_downloads"),
    files: words.t("browser.web.files"),
    autoplay: words.t("browser.web.autoplay"),
    local_fonts: words.t("browser.web.local_fonts"),
    midi: words.t("browser.web.midi"),
    place_windows: words.t("browser.web.place_windows"),
    something_else: words.t("browser.web.something_else"),
    open_window: words.t("browser.web.open_window"),
    download: words.t("browser.web.download"),
    go_elsewhere: words.t("browser.web.go_elsewhere"),
    open_app: words.t("browser.web.open_app"),
    agent: words.t_args("browser.web.agent", [TOOL]),
    not_private: words.t_args("browser.web.not_private", [SITE]),
    expired: words.t("browser.instead.certificate.expired"),
    wrong_name: words.t("browser.instead.certificate.other_site"),
    untrusted: words.t("browser.instead.certificate.unknown"),
    revoked: words.t("browser.instead.certificate.back"),
    bad_certificate: words.t("browser.instead.certificate.other"),
    risk: words.t("browser.web.risk"),
    go_on: words.t("browser.instead.open_anyway"),
    crashed: words.t("browser.instead.crashed"),
    crashed_text: words.t("browser.instead.crashed_says"),
    load_again: words.t("browser.instead.load_again"),
    stuck: words.t("browser.instead.stuck"),
    stuck_text: words.t("browser.instead.stuck_says"),
    wait: words.t("browser.web.wait"),
    stop: words.t("browser.instead.stop"),
    agent_works: words.t("browser.web.agent_works"),
    take_over: words.t("browser.agent.take_over"),
    agent_waits: words.t("browser.web.agent_is_out"),
    give_back: words.t("browser.agent.give_back"),
    agent_asks: words.t("browser.web.agent_asks"),
    agent_wants: words.t("browser.web.agent_wants"),
    resend_title: words.t("browser.web.resend_title"),
    resend_text: words.t("browser.web.resend_text"),
    resend: words.t("browser.web.resend"),
    not_started: words.t("browser.instead.not_started"),
    open_link: words.t("browser.web.open_link"),
    save_link: words.t("browser.web.save_link"),
    copy_link: words.t("browser.web.copy_link"),
    save_image: words.t("browser.web.save_image"),
    copy_image_link: words.t("browser.web.copy_image_link"),
    paste_plain: words.t("browser.web.paste_plain"),
    back: words.t("browser.address.back"),
    forward: words.t("browser.address.forward"),
    reload: words.t("browser.address.reload"),
  }
}
