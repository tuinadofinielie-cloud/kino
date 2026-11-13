//! Accès à la carte graphique, sans fenêtre.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct RenderError(pub String);

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RenderError {}

pub type Res<T> = Result<T, RenderError>;

/// Un passage de calcul : un shader et la façon d'y brancher deux textures.
pub(crate) struct Pass {
    pipeline: wgpu::ComputePipeline,
}

/// La carte graphique et les passages de base, compilés une fois.
pub struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    adapter: String,
    pub(crate) upload: Pass,
    pub(crate) download: Pass,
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
            adapter.request_device(&wgpu::DeviceDescriptor { label: Some("kino"), ..Default::default() }),
        )
        .map_err(|e| RenderError(format!("carte graphique {} inutilisable : {e}", info.name)))?;
        let upload = Pass::new(&device, "upload", include_str!("shaders/upload.wgsl"));
        let download = Pass::new(&device, "download", include_str!("shaders/download.wgsl"));
        Ok(Gpu { device, queue, adapter: format!("{} ({:?})", info.name, info.backend), upload, download })
    }

    /// Nom de la carte et de l'interface utilisée (ex. « Quadro P1000 (Dx12) »).
    pub fn adapter(&self) -> &str {
        &self.adapter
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
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (src_view, dst_view) = (view(src), view(dst));
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&dst_view) },
            ],
        });
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(src.width().div_ceil(8), src.height().div_ceil(8), 1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
