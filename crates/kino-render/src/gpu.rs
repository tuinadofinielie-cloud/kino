//! Accès à la carte graphique, sans fenêtre.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq)]
pub struct RenderError(pub String);

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

pub type Res<T> = Result<T, RenderError>;

/// Un passage de calcul : un shader, lancé sur une image entière.
pub(crate) struct Pass {
    pipeline: wgpu::ComputePipeline,
}

/// La carte graphique et les passages de base, compilés une fois.
pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    name: String,
    pub(crate) upload: Pass,
    pub(crate) download: Pass,
    pub(crate) display: Pass,
    pub(crate) composite: Pass,
    /// Les masques d'un calque (`masks.rs`).
    pub(crate) mask: Pass,
    /// Le cache de piste (calque de la piste au-dessus).
    pub(crate) matte: Pass,
    /// Le flou de mouvement : somme pondérée des poses d'un calque.
    pub(crate) motion_blur: Pass,
    /// Lecture filtrée (bilinéaire), bords prolongés.
    pub(crate) sampler: wgpu::Sampler,
    /// Branchements communs aux shaders d'effets.
    pub(crate) effect_layout: wgpu::BindGroupLayout,
    pub(crate) effect_pipeline_layout: wgpu::PipelineLayout,
    /// Effets déjà compilés, par code source.
    pub(crate) effects: Mutex<HashMap<String, wgpu::ComputePipeline>>,
    /// Tables de couleurs déjà chargées (`lut.rs`).
    pub(crate) luts: Mutex<crate::lut::Cache>,
    /// La table vide (un texel), branchée quand un effet n'en a pas.
    pub(crate) no_lut: wgpu::TextureView,
    /// Les oscilloscopes (`scopes.rs`) : compter les pixels, puis dessiner.
    pub(crate) scope_count: Pass,
    pub(crate) scope_draw: Pass,
}

impl Gpu {
    /// Ouvre la carte la plus puissante ; à défaut, le rendu logiciel du
    /// système (WARP sous Windows), plus lent mais toujours là. La variable
    /// d'environnement `KINO_RENDER_SOFTWARE=1` impose le rendu logiciel.
    pub fn new() -> Res<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let request = |force_fallback_adapter| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter,
                ..Default::default()
            }))
        };
        // KINO_RENDER_SOFTWARE=1 : rendu logiciel imposé (vérifier une machine sans carte).
        let software = std::env::var_os("KINO_RENDER_SOFTWARE").is_some_and(|v| v == "1");
        let adapter = if software { request(true) } else { request(false).or_else(|_| request(true)) }
            .map_err(|e| RenderError(format!("aucune carte graphique utilisable : {e}")))?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(
            // Les limites réelles de la carte : souvent 16 384 px de côté au lieu des 8 192 par défaut.
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("kino"),
                required_limits: adapter.limits(),
                ..Default::default()
            }),
        )
        .map_err(|e| RenderError(format!("carte graphique {} inutilisable : {e}", info.name)))?;
        let upload = Pass::new(&device, "upload", include_str!("shaders/upload.wgsl"));
        let download = Pass::new(&device, "download", include_str!("shaders/download.wgsl"));
        let composite = Pass::new(&device, "composite", include_str!("shaders/composite.wgsl"));
        let display = Pass::new(&device, "display", include_str!("shaders/display.wgsl"));
        let mask = Pass::new(&device, "mask", include_str!("shaders/mask.wgsl"));
        let matte = Pass::new(&device, "matte", include_str!("shaders/matte.wgsl"));
        let motion_blur = Pass::new(&device, "motion_blur", include_str!("shaders/motion_blur.wgsl"));
        let scope_count = Pass::new(&device, "scope_count", include_str!("shaders/scope_count.wgsl"));
        let scope_draw = Pass::new(&device, "scope_draw", include_str!("shaders/scope_draw.wgsl"));
        let no_lut = crate::lut::texture(&device, &queue, 1, &[[0.0; 3]]);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bilinéaire"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let effect_layout = crate::effects::bind_group_layout(&device);
        let effect_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("effets"),
            bind_group_layouts: &[Some(&effect_layout)],
            immediate_size: 0,
        });
        Ok(Gpu {
            device,
            queue,
            instance,
            adapter,
            name: format!("{} ({:?})", info.name, info.backend),
            upload,
            download,
            display,
            composite,
            mask,
            matte,
            motion_blur,
            sampler,
            effect_layout,
            effect_pipeline_layout,
            effects: Mutex::new(HashMap::new()),
            luts: Mutex::new(Default::default()),
            no_lut,
            scope_count,
            scope_draw,
        })
    }

    /// Nom de la carte et de l'interface utilisée (ex. « Quadro P1000 (Dx12) »).
    pub fn adapter(&self) -> &str {
        &self.name
    }

    /// Les objets wgpu de la carte ouverte (instance, carte, appareil, file),
    /// pour que l'interface dessine sur la même carte et affiche les images
    /// rendues sans les recopier.
    pub fn handles(&self) -> (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue) {
        (self.instance.clone(), self.adapter.clone(), self.device.clone(), self.queue.clone())
    }

    /// Plus grand côté d'image que la carte accepte.
    pub fn max_side(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Attend que la carte ait fini tout ce qu'on lui a envoyé (chronométrer
    /// un rendu, sinon on ne mesure que l'envoi des ordres).
    pub fn finish(&self) -> Res<()> {
        self.wait()
    }

    /// Attend que la carte ait fini tout ce qu'on lui a envoyé.
    pub(crate) fn wait(&self) -> Res<()> {
        self.device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: None })
            .map(|_| ())
            .map_err(|e| RenderError(format!("la carte graphique ne répond plus : {e}")))
    }
}

impl Pass {
    fn new(device: &wgpu::Device, name: &str, source: &str) -> Pass {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(name),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        Pass { pipeline }
    }

    /// Lance le shader sur toute l'image : `src` lue, `dst` écrite.
    pub(crate) fn run(&self, gpu: &Gpu, src: &wgpu::Texture, dst: &wgpu::Texture) {
        let (src_view, dst_view) = (view(src), view(dst));
        self.dispatch(
            gpu,
            &[wgpu::BindingResource::TextureView(&src_view), wgpu::BindingResource::TextureView(&dst_view)],
            (src.width(), src.height()),
        );
    }

    /// Lance le shader sur une image de taille `size`, les ressources étant
    /// branchées dans l'ordre (binding 0, 1, 2…) du groupe 0.
    pub(crate) fn dispatch(&self, gpu: &Gpu, resources: &[wgpu::BindingResource<'_>], size: (u32, u32)) {
        let entries: Vec<_> = resources
            .iter()
            .enumerate()
            .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
            .collect();
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(size.0.div_ceil(8), size.1.div_ceil(8), 1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

pub(crate) fn view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}
