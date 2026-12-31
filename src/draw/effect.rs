//! Direct2D effects described to the compositor, which runs them on the graphics card.
use super::Gfx;
use windows::core::{h, implement, Interface, Result, GUID, HSTRING, PCWSTR};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::{E_BOUNDS, E_INVALIDARG};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COMPOSITE_MODE_SOURCE_IN;
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1Border, CLSID_D2D1ColorMatrix, CLSID_D2D1Composite, CLSID_D2D1GammaTransfer, CLSID_D2D1GaussianBlur,
    D2D1_BORDER_EDGE_MODE_WRAP,
};
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::{CompositionBrush, CompositionEffectBrush, CompositionEffectSourceParameter};

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    name: HSTRING,
    id: GUID,
    properties: Vec<IPropertyValue>,
    sources: Vec<IGraphicsEffectSource>,
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.clone())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        self.properties.get(i as usize).cloned().ok_or(E_BOUNDS.into())
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or(E_BOUNDS.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

fn effect(name: &str, id: GUID, properties: Vec<IPropertyValue>, sources: Vec<IGraphicsEffectSource>) -> IGraphicsEffect {
    Effect { name: name.into(), id, properties, sources }.into()
}

fn source(name: &HSTRING) -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(name)?.cast()
}

fn number(v: f32) -> Result<IPropertyValue> {
    PropertyValue::CreateSingle(v)?.cast()
}

fn whole(v: u32) -> Result<IPropertyValue> {
    PropertyValue::CreateUInt32(v)?.cast()
}

impl Gfx {
    fn effect_brush(&self, e: &IGraphicsEffect, sources: &[(&HSTRING, CompositionBrush)]) -> Result<CompositionEffectBrush> {
        let b = self.c.CreateEffectFactory(e)?.CreateBrush()?;
        for (name, brush) in sources {
            b.SetSourceParameter(name, brush)?;
        }
        Ok(b)
    }

    /// Whatever is behind the window: blurred, with deeper colours, and with its brightness bent along a curve that
    /// ends at `white`. A white page behind comes out no brighter than that, so light text stays readable, while a
    /// `lift` below 1 lets dark colours keep their glow instead of sinking to black.
    pub fn backdrop(&self, blur: f32, saturation: f32, white: f32, lift: f32) -> Result<CompositionEffectBrush> {
        let s = saturation;
        let grey = [0.2126 * (1.0 - s), 0.7152 * (1.0 - s), 0.0722 * (1.0 - s)];
        let mut m = [0f32; 20];
        for from in 0..3 {
            for to in 0..3 {
                m[from * 4 + to] = grey[from] + if from == to { s } else { 0.0 };
            }
        }
        m[15] = 1.0;
        let yes = |v: bool| -> Result<IPropertyValue> { PropertyValue::CreateBoolean(v)?.cast() };
        // Blur: deviation, "balanced" quality, hard borders.
        let blurred = effect("blur", CLSID_D2D1GaussianBlur, vec![number(blur)?, whole(1)?, whole(1)?], vec![source(h!("behind"))?]);
        let toned = effect(
            "tone",
            CLSID_D2D1ColorMatrix,
            vec![PropertyValue::CreateSingleArray(&m)?.cast()?, whole(1)?, yes(true)?],
            vec![blurred.cast()?],
        );
        // For each channel: height, exponent, offset, and whether to leave it alone. Then whether to clamp.
        let mut curve = Vec::new();
        for alpha in [false, false, false, true] {
            curve.extend([number(if alpha { 1.0 } else { white })?, number(if alpha { 1.0 } else { lift })?, number(0.0)?, yes(alpha)?]);
        }
        curve.push(yes(true)?);
        let bent = effect("curve", CLSID_D2D1GammaTransfer, curve, vec![toned.cast()?]);
        self.effect_brush(&bent, &[(h!("behind"), self.c.CreateHostBackdropBrush()?.cast()?)])
    }

    /// `light` seen only where both masks are.
    pub fn through(&self, light: &impl Interface, shape: &impl Interface, sweep: &impl Interface) -> Result<CompositionEffectBrush> {
        let only = |name: &str, mask: IGraphicsEffectSource, what: IGraphicsEffectSource| -> Result<IGraphicsEffect> {
            Ok(effect(name, CLSID_D2D1Composite, vec![whole(D2D1_COMPOSITE_MODE_SOURCE_IN.0 as u32)?], vec![mask, what]))
        };
        let shaped = only("shaped", source(h!("shape"))?, source(h!("light"))?)?;
        let swept = only("swept", source(h!("sweep"))?, shaped.cast()?)?;
        self.effect_brush(&swept, &[(h!("light"), light.cast()?), (h!("shape"), shape.cast()?), (h!("sweep"), sweep.cast()?)])
    }

    /// Repeats a picture in both directions.
    pub fn tiled(&self, picture: &impl Interface) -> Result<CompositionEffectBrush> {
        let wrap = D2D1_BORDER_EDGE_MODE_WRAP.0 as u32;
        let e = effect("tiled", CLSID_D2D1Border, vec![whole(wrap)?, whole(wrap)?], vec![source(h!("tile"))?]);
        self.effect_brush(&e, &[(h!("tile"), picture.cast()?)])
    }
}
