import { useEffect } from "react";
import { useEngine } from "../../shared/store";
import { screensOf } from "../../shared/screens";
import { DEFAULT_THEME, SlideRender, ccliFooter, liveProps, mediaById, slideBackground, slideElements, slideMedia, themeFor } from "./render";
import StageView, { stageLayoutFor, useSongSince } from "./StageView";

type Kind = "audience" | "stage" | "stream";

// Re-exported so existing imports keep working.
export { SlideRender } from "./render";

/** A stage screen: the layout chosen for it in Settings › Screens (or the first / built-in one). */
function StageScreen({ screen }: { screen?: number }) {
  const { live, show, layers } = useEngine();
  const songSince = useSongSince(live);
  const layoutId = show && screen != null ? screensOf(show).find((s) => s.id === screen)?.stage_layout : null;
  return (
    <div className="stage-display">
      <StageView layout={stageLayoutFor(show, layoutId)} d={{ show, live, layers, songSince }} />
    </div>
  );
}

/** Full-window output (opened by the Presenter on another display). */
export default function OutputView({ kind, screen }: { kind: Kind; screen?: number }) {
  const { live, show, layers } = useEngine();
  // This screen's own theme (Settings › Screens), if it has one.
  const screenTheme = show && screen != null ? screensOf(show).find((s) => s.id === screen)?.theme : "";
  const override = screenTheme ? show?.themes.find((t) => t.name === screenTheme) : undefined;

  useEffect(() => {
    document.body.classList.add("output-body", `output-${kind}`);
    return () => document.body.classList.remove("output-body", `output-${kind}`);
  }, [kind]);

  if (kind === "stage") return <StageScreen screen={screen} />;

  // With no slide live (Clear Slide) only the media layer stays up, like ProPresenter.
  const theme = live ? (override ?? themeFor(show, live.presentation)) : { ...DEFAULT_THEME, background_color: "" };
  const slide = show?.presentations.find((p) => p.id === live?.presentation)?.slides.find((s) => s.id === live?.slide);
  // Media layer wins; then media dragged onto the live slide; then the theme's background.
  const background = mediaById(show, layers.media) ?? (live ? (slideMedia(show, slide) ?? slideBackground(show, theme, null)) : null);
  return (
    <div className={`output output-${kind}`}>
      <SlideRender
        text={live?.text ?? ""}
        theme={theme}
        background={background}
        kind={kind}
        play
        countdown={kind === "audience" && layers.countdown?.show_on_audience ? layers.countdown : null}
        props={liveProps(show, layers.props)}
        style={live ? slide?.style : null}
        elements={live ? slideElements(show, slide) : []}
        footer={live ? ccliFooter(show, live.presentation, live.slide, kind === "stream" ? "stream" : "audience") : ""}
      />
    </div>
  );
}
