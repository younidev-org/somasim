// Generate a low-contrast environment locally so the viewer works offline.
import "@kitware/vtk.js/Rendering/OpenGL/Skybox";
import vtkDataArray from "@kitware/vtk.js/Common/Core/DataArray";
import vtkImageData from "@kitware/vtk.js/Common/DataModel/ImageData";
import type { vtkRenderer as Renderer } from "@kitware/vtk.js/Rendering/Core/Renderer";
import vtkSkybox from "@kitware/vtk.js/Rendering/Core/Skybox";
import vtkTexture from "@kitware/vtk.js/Rendering/Core/Texture";
import type { SkyboxPreset } from "./useSkybox";

const palettes = {
  studio: { lower: [39, 45, 54], upper: [89, 109, 131] },
  light: { lower: [169, 182, 196], upper: [232, 237, 242] },
  midnight: { lower: [11, 14, 24], upper: [37, 54, 75] },
};
const faceSize = 64;

function makeTexture(preset: Exclude<SkyboxPreset, "off">) {
  const { lower, upper } = palettes[preset];
  const texture = vtkTexture.newInstance({ interpolate: true, edgeClamp: true });
  for (let face = 0; face < 6; face++) {
    const pixels = new Uint8Array(faceSize * faceSize * 4);
    for (let row = 0; row < faceSize; row++) {
      const v = 2 * (row + 0.5) / faceSize - 1;
      // vtkSkybox reflects X and Z. A Y gradient keeps neighboring texels consistent across faces.
      const y = face === 2 ? 1 : face === 3 ? -1 : v;
      for (let column = 0; column < faceSize; column++) {
        const u = 2 * (column + 0.5) / faceSize - 1;
        const height = 0.5 + 0.5 * y / Math.hypot(u, v, 1);
        const light = height * height * (3 - 2 * height);
        const index = (row * faceSize + column) * 4;
        for (let channel = 0; channel < 3; channel++) {
          pixels[index + channel] = Math.round(lower[channel] + light * (upper[channel] - lower[channel]));
        }
        pixels[index + 3] = 255;
      }
    }
    const image = vtkImageData.newInstance();
    image.setDimensions(faceSize, faceSize, 1);
    image.getPointData().setScalars(vtkDataArray.newInstance({ numberOfComponents: 4, values: pixels }));
    texture.setInputData(image, face);
  }
  return texture;
}

export function createSkybox(renderer: Renderer) {
  const actor = vtkSkybox.newInstance({ format: "box", useBounds: false, pickable: false });
  const textures = new Map<Exclude<SkyboxPreset, "off">, ReturnType<typeof makeTexture>>();
  return {
    setPreset(preset: SkyboxPreset) {
      // vtk.js can traverse the skybox during another actor's opaque pass, even when hidden.
      if (preset === "off") {
        renderer.removeActor(actor);
        return;
      }
      let texture = textures.get(preset);
      if (!texture) {
        texture = makeTexture(preset);
        textures.set(preset, texture);
      }
      actor.removeAllTextures();
      actor.addTexture(texture);
      renderer.addActor(actor);
    },
    delete() {
      actor.delete();
      for (const texture of textures.values()) texture.delete();
    },
  };
}
