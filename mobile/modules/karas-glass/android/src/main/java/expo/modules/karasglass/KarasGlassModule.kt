package expo.modules.karasglass

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

/**
 * Glass chrome on Android 12+: `KarasGlassTargetView` records the
 * content under the chrome, `KarasGlassView` draws that recording blurred,
 * bent at the rim and lit (Android 13+), behind a bar. It reports how it
 * draws (`onGlassState`): the bar falls back to an opaque tint when it cannot blur.
 */
class KarasGlassModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("KarasGlass")

    View(GlassTargetView::class) {
      Name("KarasGlassTargetView")
    }

    View(GlassView::class) {
      Name("KarasGlassView")
      Events("onGlassState")

      Prop("targetId") { view: GlassView, id: Int? -> view.setTargetId(id) }
      Prop("radius") { view: GlassView, radius: Float -> view.setRadius(radius) }
      Prop("cornerRadius") { view: GlassView, radius: Float -> view.setCornerRadius(radius) }
      Prop("fill") { view: GlassView, fill: String? -> view.setFill(fill) }
      Prop("refraction") { view: GlassView, dp: Float -> view.setRefraction(dp) }
      Prop("refractionAmount") { view: GlassView, dp: Float -> view.setRefractionAmount(dp) }
      Prop("magnify") { view: GlassView, value: Float -> view.setMagnify(value) }
      Prop("saturation") { view: GlassView, value: Float -> view.setSaturation(value) }
      Prop("rimColor") { view: GlassView, color: String? -> view.setRimColor(color) }
      Prop("rimWidth") { view: GlassView, dp: Float -> view.setRimWidth(dp) }
    }
  }
}
