// Build the vtk.js pipelines once. Scrubbing replaces inputs without replacing the camera.
import "@kitware/vtk.js/Rendering/OpenGL/Profiles/Geometry";
import "@kitware/vtk.js/Rendering/OpenGL/SphereMapper";
import "@kitware/vtk.js/Rendering/OpenGL/ImageMapper";
import "@kitware/vtk.js/Rendering/OpenGL/ImageSlice";
import vtkDataArray from "@kitware/vtk.js/Common/Core/DataArray";
import type { vtkImageData as ImageData } from "@kitware/vtk.js/Common/DataModel/ImageData";
import vtkPolyData, { type vtkPolyData as PolyData } from "@kitware/vtk.js/Common/DataModel/PolyData";
import vtkCubeSource from "@kitware/vtk.js/Filters/Sources/CubeSource";
import vtkSphereSource from "@kitware/vtk.js/Filters/Sources/SphereSource";
import vtkActor from "@kitware/vtk.js/Rendering/Core/Actor";
import vtkColorTransferFunction from "@kitware/vtk.js/Rendering/Core/ColorTransferFunction";
import vtkSphereMapper from "@kitware/vtk.js/Rendering/Core/SphereMapper";
import vtkAxesActor from "@kitware/vtk.js/Rendering/Core/AxesActor";
import vtkOrientationMarkerWidget from "@kitware/vtk.js/Interaction/Widgets/OrientationMarkerWidget";
import { Corners } from "@kitware/vtk.js/Interaction/Widgets/OrientationMarkerWidget/Constants";
import type { Bounds, Vector3 } from "@kitware/vtk.js/types";
import vtkImageMapper from "@kitware/vtk.js/Rendering/Core/ImageMapper";
import { SlicingMode } from "@kitware/vtk.js/Rendering/Core/ImageMapper/Constants";
import vtkImageSlice from "@kitware/vtk.js/Rendering/Core/ImageSlice";
import vtkMapper from "@kitware/vtk.js/Rendering/Core/Mapper";
import vtkGenericRenderWindow from "@kitware/vtk.js/Rendering/Misc/GenericRenderWindow";
import type { Region } from "../types";
import type { CellDataset } from "./RunDataset";
import { fieldPalettes, type FieldPalette } from "./FieldControls";
import type { ViewDirection } from "./ViewportTools";
import type { PickRay } from "./Probe";
import { populationRgb } from "./populationColor";
import { createSkybox } from "./Skybox";
import type { SkyboxPreset } from "./useSkybox";

const extraSampleScale = 1.5;
const softEdgePixelLimit = 3_000_000;

function regionActor(region: Region) {
  const source = region.shape === "box" ? vtkCubeSource.newInstance({
    center: region.min_um.map((low, axis) => (low + region.max_um[axis]) / 2) as [number, number, number],
    xLength: region.max_um[0] - region.min_um[0],
    yLength: region.max_um[1] - region.min_um[1],
    zLength: region.max_um[2] - region.min_um[2],
  }) : vtkSphereSource.newInstance({ center: region.center_um, radius: region.radius_um,
    thetaResolution: 16, phiResolution: 8 });
  const mapper = vtkMapper.newInstance();
  mapper.setInputConnection(source.getOutputPort());
  const actor = vtkActor.newInstance();
  actor.setMapper(mapper);
  actor.getProperty().setRepresentationToWireframe();
  actor.getProperty().setColor(0.64, 0.79, 0.93);
  actor.getProperty().setOpacity(0.48);
  return { actor, delete: () => { actor.delete(); mapper.delete(); source.delete(); } };
}

function colorCells({ polyData }: CellDataset) {
  const pointData = polyData.getPointData();
  const count = polyData.getNumberOfPoints();
  if (!count || pointData.getArrayByName("soma_color")) return;
  const populations = pointData.getArrayByName("population")!.getData();
  const arrests = pointData.getArrayByName("arrested")!.getData();
  const palette = new Map<number, [number[], number[]]>();
  const arrestTint = [21, 47, 67];
  const colors = new Uint8Array(count * 3);
  for (let index = 0; index < count; index++) {
    const slot = populations[index];
    if (!palette.has(slot)) {
      const rgb = populationRgb(slot);
      palette.set(slot, [rgb, rgb.map((value, axis) => 0.42 * value + 0.58 * arrestTint[axis])]);
    }
    colors.set(palette.get(slot)![arrests[index] ? 1 : 0], index * 3);
  }
  pointData.setScalars(vtkDataArray.newInstance({ name: "soma_color", numberOfComponents: 3, values: colors }));
}

function compactCells(source: PolyData, visible: number[]): PolyData {
  const points = source.getPoints().getData();
  const diameters = source.getPointData().getArrayByName("diameter_um")!.getData();
  const colors = source.getPointData().getScalars().getData();
  const positions = new Float64Array(visible.length * 3);
  const sizes = new Float64Array(visible.length);
  const rgb = new Uint8Array(visible.length * 3);
  visible.forEach((slot, index) => {
    positions.set(points.subarray(slot * 3, slot * 3 + 3), index * 3);
    sizes[index] = diameters[slot];
    rgb.set(colors.subarray(slot * 3, slot * 3 + 3), index * 3);
  });
  const polyData = vtkPolyData.newInstance();
  polyData.getPoints().setData(positions, 3);
  polyData.getPointData().addArray(vtkDataArray.newInstance({ name: "diameter_um", values: sizes }));
  polyData.getPointData().setScalars(vtkDataArray.newInstance({ name: "soma_color", numberOfComponents: 3, values: rgb }));
  return polyData;
}

function physicalCellBounds(polyData: PolyData): Bounds {
  const points = polyData.getPoints().getData();
  const diameters = polyData.getPointData().getArrayByName("diameter_um")!.getData();
  const bounds: Bounds = [Infinity, -Infinity, Infinity, -Infinity, Infinity, -Infinity];
  for (let i = 0; i < diameters.length; i++) {
    const radius = diameters[i] / 2;
    for (let axis = 0; axis < 3; axis++) {
      const center = points[3 * i + axis];
      bounds[axis * 2] = Math.min(bounds[axis * 2], center - radius);
      bounds[axis * 2 + 1] = Math.max(bounds[axis * 2 + 1], center + radius);
    }
  }
  return bounds;
}

export function createVtkScene(host: HTMLElement) {
  const window = vtkGenericRenderWindow.newInstance({ background: [0.067, 0.098, 0.133], listenWindowResize: false });
  window.setContainer(host);
  const view = window.getApiSpecificRenderWindow();
  const renderer = window.getRenderer();
  const skybox = createSkybox(renderer);
  const camera = renderer.getActiveCamera();
  camera.setPosition(1, -1, 1);
  camera.setViewUp(0, 0, 1);
  camera.setParallelProjection(true);
  // The sphere shader draws the exact radius and depth using a single triangle per cell.
  const spheres = vtkSphereMapper.newInstance({ scaleArray: "diameter_um", scaleFactor: 0.5 });
  const cells = vtkActor.newInstance();
  cells.setMapper(spheres);
  // A headlight alone tends to black at grazing angles. Keep some population color at the rim.
  cells.getProperty().setAmbient(0.32);
  cells.getProperty().setDiffuse(0.68);
  cells.setVisibility(false);
  renderer.addActor(cells);

  const rulerGeometry = vtkPolyData.newInstance();
  const rulerMapper = vtkMapper.newInstance();
  rulerMapper.setInputData(rulerGeometry);
  const ruler = vtkActor.newInstance({ useBounds: false, pickable: false, visibility: false });
  ruler.setMapper(rulerMapper);
  ruler.getProperty().setColor(1, 0.35, 0.62);
  ruler.getProperty().setAmbient(1);
  ruler.getProperty().setDiffuse(0);
  ruler.getProperty().setPointSize(7);
  ruler.getProperty().setLineWidth(3);
  renderer.addActor(ruler);

  const imageMapper = vtkImageMapper.newInstance();
  const slice = vtkImageSlice.newInstance();
  const colors = vtkColorTransferFunction.newInstance();
  slice.setMapper(imageMapper);
  slice.getProperty().setInterpolationTypeToNearest();
  slice.getProperty().setOpacity(0.74);
  slice.getProperty().setRGBTransferFunction(0, colors);
  // The shader must use the physical concentration range shown in the legend.
  slice.getProperty().setUseLookupTableScalarRange(true);
  slice.setVisibility(false);
  renderer.addViewProp(slice);

  let regions: ReturnType<typeof regionActor>[] = [];
  const axes = vtkAxesActor.newInstance();
  const orientation = vtkOrientationMarkerWidget.newInstance({ actor: axes, interactor: window.getInteractor() });
  orientation.setViewportCorner(Corners.BOTTOM_LEFT);
  orientation.setViewportSize(0.095);
  orientation.setMinPixelSize(45);
  orientation.setMaxPixelSize(75);
  orientation.setEnabled(true);

  let cellBounds: Bounds | undefined;
  // Decoded frames are immutable apart from display colors. Keep full-sphere bounds only while a frame is reachable.
  const fullCellBounds = new WeakMap<PolyData, Bounds>();
  let filteredCells: PolyData | undefined;
  let sliceVisible = false;
  let colorScale: { low: number; high: number; palette: FieldPalette } | undefined;
  let geometryChanged = true;
  let currentSkybox: SkyboxPreset = "off";
  let fittedSpan = 0;
  let autoFit = true;
  const interaction = window.getInteractor().onStartInteraction(() => { autoFit = false; });
  function render() {
    if (host.clientWidth && host.clientHeight) window.getRenderWindow().render();
  }
  const resize = new ResizeObserver(() => {
    const { width, height } = host.getBoundingClientRect();
    if (!width || !height) return;
    // The sphere shader discards fragments outside the circle. Sample finer on low-DPI
    // displays while limiting the extra raster cost of a large viewport.
    const scale = Math.max(globalThis.devicePixelRatio || 1,
      Math.min(extraSampleScale, Math.sqrt(softEdgePixelLimit / (width * height))));
    const pixelWidth = Math.floor(width * scale);
    const pixelHeight = Math.floor(height * scale);
    const [previousWidth, previousHeight] = view.getSize();
    if (pixelWidth === previousWidth && pixelHeight === previousHeight) return;
    view.setSize(pixelWidth, pixelHeight);
    orientation.updateViewport();
    // Resizing the drawing buffer clears it even when playback is paused.
    render();
  });
  resize.observe(host);

  function draw(fit = false) {
    // Paint-only changes leave the camera and clipping range intact.
    if ((fit || geometryChanged) && (cellBounds || sliceVisible || regions.length > 0)) {
      const bounds = renderer.computeVisiblePropBounds();
      // SphereMapper's data bounds describe centers. Account for radii when fitting and clipping.
      if (cellBounds) {
        for (let axis = 0; axis < 6; axis++) {
          const combine = axis % 2 === 0 ? Math.min : Math.max;
          bounds[axis] = combine(bounds[axis], cellBounds[axis]);
        }
      }
      const span = Math.max(bounds[1] - bounds[0], bounds[3] - bounds[2], bounds[5] - bounds[4]);
      if (fit || (autoFit && span > fittedSpan * 1.25)) {
        renderer.resetCamera(bounds);
        fittedSpan = span;
        orientation.updateMarkerOrientation();
      } else {
        renderer.resetCameraClippingRange(bounds);
      }
    }
    geometryChanged = false;
    render();
  }

  function replaceRegions(geometry: Region[]) {
    geometryChanged = true;
    for (const region of regions) {
      renderer.removeActor(region.actor);
      region.delete();
    }
    regions = geometry.map(regionActor);
    for (const { actor } of regions) renderer.addActor(actor);
  }

  return {
    draw,
    ray(clientX: number, clientY: number): PickRay | undefined {
      const canvas = host.querySelector("canvas");
      const rect = canvas?.getBoundingClientRect();
      if (!canvas || !rect?.width || !rect.height) return;
      if (!("displayToWorld" in view)) return;
      const x = (clientX - rect.left) * canvas.width / rect.width;
      const y = (rect.bottom - clientY) * canvas.height / rect.height;
      const origin = view.displayToWorld(x, y, 0, renderer);
      const far = view.displayToWorld(x, y, 1, renderer);
      const delta = far.map((coordinate, i) => coordinate - origin[i]);
      const length = Math.hypot(...delta);
      if (length > 0) return { origin, length, direction: delta.map(value => value / length) as Vector3 };
    },
    orient(direction: ViewDirection) {
      const vector: Vector3 = direction === "x" ? [1, 0, 0] : direction === "y" ? [0, 1, 0]
        : direction === "z" ? [0, 0, 1] : [1, -1, 1];
      const target = camera.getFocalPoint();
      camera.setPosition(target[0] + vector[0], target[1] + vector[1], target[2] + vector[2]);
      camera.setViewUp(0, direction === "z" ? 1 : 0, direction === "z" ? 0 : 1);
      camera.setParallelProjection(direction !== "perspective");
      autoFit = true;
      draw(true);
    },
    setSliceOpacity(value: number) {
      slice.getProperty().setOpacity(value);
    },
    setSkybox(preset: SkyboxPreset) {
      currentSkybox = preset;
      skybox.setPreset(preset);
    },
    async capture(transparent = false) {
      if (!host.clientWidth || !host.clientHeight) throw new Error("The viewport is unavailable.");
      const background = renderer.getBackground();
      if (transparent) {
        skybox.setPreset("off");
        renderer.setBackground(0, 0, 0, 0);
      }
      let capture: Promise<string> | undefined;
      try {
        // vtk captures during the render, before WebGL can clear the drawing buffer.
        [capture] = window.getRenderWindow().captureImages("image/png");
        if (!capture) throw new Error("The viewport could not be captured.");
        render();
      } finally {
        if (transparent) {
          renderer.setBackground(background);
          skybox.setPreset(currentSkybox);
          render();
        }
      }
      const png = await capture;
      return new Blob([Uint8Array.from(atob(png.slice(png.indexOf(",") + 1)), char => char.charCodeAt(0))], { type: "image/png" });
    },
    fit() {
      autoFit = true;
      draw(true);
    },
    replaceRegions,
    setCells(data: CellDataset | null, visible?: number[]) {
      geometryChanged = true;
      const previous = filteredCells;
      filteredCells = undefined;
      cellBounds = undefined;
      if (data?.polyData.getNumberOfPoints() && visible?.length !== 0) {
        colorCells(data);
        if (visible) filteredCells = compactCells(data.polyData, visible);
        const input = filteredCells ?? data.polyData;
        spheres.setInputData(input);
        // Filter-specific bounds belong to that compacted copy. Reuse bounds when revisiting an unfiltered frame.
        cellBounds = filteredCells ? physicalCellBounds(input) : fullCellBounds.get(input);
        if (!cellBounds) {
          cellBounds = physicalCellBounds(input);
          fullCellBounds.set(input, cellBounds);
        }
      } else {
        spheres.setInputData(null);
      }
      cells.setVisibility(!!cellBounds);
      previous?.delete();
    },
    setRuler(points: Vector3[]) {
      ruler.setVisibility(points.length > 0);
      rulerGeometry.getPoints().setData(Float64Array.from(points.flat()), 3);
      rulerGeometry.getVerts().setData(Uint32Array.from(points.length > 1 ? [1, 0, 1, 1] : points.length ? [1, 0] : []));
      rulerGeometry.getLines().setData(Uint32Array.from(points.length > 1 ? [2, 0, 1] : []));
      rulerGeometry.modified();
    },
    setSlice(image: ImageData | null, axis: number, index: number, range: [number, number] | undefined, palette: FieldPalette) {
      const nextVisible = !!image && !!range;
      geometryChanged ||= sliceVisible !== nextVisible;
      sliceVisible = nextVisible;
      slice.setVisibility(sliceVisible);
      if (!image || !range) {
        // Let the playback cache own the grid after the user hides this layer.
        if (imageMapper.getInputData()) imageMapper.setInputData(null);
        return;
      }
      const mode = [SlicingMode.I, SlicingMode.J, SlicingMode.K][axis];
      if (imageMapper.getInputData() !== image || imageMapper.getSlicingMode() !== mode || imageMapper.getSlice() !== index) {
        geometryChanged = true;
        imageMapper.setInputData(image);
        imageMapper.setSlicingMode(mode);
        imageMapper.setSlice(index);
      }
      const [low, high] = range;
      // A stable color scale needs no new transfer-function points on the next snapshot.
      if (colorScale?.low === low && colorScale.high === high && colorScale.palette === palette) return;
      colorScale = { low, high, palette };
      colors.removeAllPoints();
      const stops = fieldPalettes[palette].rgb;
      const span = high - low || 1;
      stops.forEach(([r, g, b], stop) => colors.addRGBPoint(low + span * stop / (stops.length - 1), r / 255, g / 255, b / 255));
    },
    delete() {
      resize.disconnect();
      interaction.unsubscribe();
      replaceRegions([]);
      orientation.setEnabled(false);
      orientation.delete();
      axes.delete();
      window.delete();
      skybox.delete();
      cells.delete();
      spheres.delete();
      filteredCells?.delete();
      ruler.delete();
      rulerMapper.delete();
      rulerGeometry.delete();
      slice.delete();
      imageMapper.delete();
      colors.delete();
    },
  };
}
