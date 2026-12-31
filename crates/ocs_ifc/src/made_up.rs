//! Made-up IFC files for tests, written object by object.

/// A direction and place in space.
#[derive(Clone, Copy)]
pub struct At {
    pub point: [f64; 3],
    /// The object's own upward direction.
    pub up: [f64; 3],
    /// Its own first direction, square to `up`.
    pub along: [f64; 3],
}

impl At {
    /// Upright at a point.
    pub fn new(point: [f64; 3]) -> At {
        At { point, up: [0., 0., 1.], along: [1., 0., 0.] }
    }

    /// Upright at a point and turned round the vertical, degrees.
    pub fn turned(point: [f64; 3], degrees: f64) -> At {
        let (s, c) = degrees.to_radians().sin_cos();
        At { along: [c, s, 0.], ..At::new(point) }
    }
}

/// The outline an object is drawn out of.
#[derive(Clone, Copy)]
pub enum Outline {
    /// Its breadth along and across, round its middle.
    Rectangle(f64, f64),
    Circle(f64),
    /// The outer radius and the thickness.
    Pipe(f64, f64),
}

/// A file being written. Lengths are given in metres.
pub struct MadeUp {
    out: Vec<String>,
    units: f64,
    site: usize,
    storey: usize,
    storeys: Vec<(usize, Vec<usize>)>,
    building: usize,
}

impl MadeUp {
    /// A file in millimetres or metres whose site stands at `at`.
    pub fn new(at: At, millimetres: bool) -> MadeUp {
        let mut f = MadeUp { out: Vec::new(), units: if millimetres { 1000. } else { 1. }, site: 0, storey: 0, storeys: Vec::new(), building: 0 };
        let world = f.place(At::new([0.; 3]));
        let context = f.add(format!("IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#{world},$)"));
        let unit = f.add(format!("IFCSIUNIT(*,.LENGTHUNIT.,{},.METRE.)", if millimetres { ".MILLI." } else { "$" }));
        let units = f.add(format!("IFCUNITASSIGNMENT((#{unit}))"));
        let gid = f.gid();
        let project = f.add(format!("IFCPROJECT('{gid}',$,'Made up',$,$,$,$,(#{context}),#{units})"));
        let at = f.place(at);
        f.site = f.add(format!("IFCLOCALPLACEMENT($,#{at})"));
        let gid = f.gid();
        f.building = f.add(format!("IFCBUILDING('{gid}',$,'Building',$,$,#{},$,$,.ELEMENT.,$,$,$)", f.site));
        let gid = f.gid();
        f.add(format!("IFCRELAGGREGATES('{gid}',$,$,$,#{project},(#{}))", f.building));
        f
    }

    fn add(&mut self, entity: String) -> usize {
        self.out.push(entity);
        self.out.len()
    }

    fn gid(&self) -> String {
        format!("{:0>22}", self.out.len() + 1)
    }

    fn place(&mut self, at: At) -> usize {
        let p = at.point.map(|v| v * self.units);
        let point = self.add(format!("IFCCARTESIANPOINT(({:.6},{:.6},{:.6}))", p[0], p[1], p[2]));
        let up = self.add(format!("IFCDIRECTION(({:.12},{:.12},{:.12}))", at.up[0], at.up[1], at.up[2]));
        let along = self.add(format!("IFCDIRECTION(({:.12},{:.12},{:.12}))", at.along[0], at.along[1], at.along[2]));
        self.add(format!("IFCAXIS2PLACEMENT3D(#{point},#{up},#{along})"))
    }

    /// What is added from here on is in this storey.
    pub fn storey(&mut self, name: &str) {
        let gid = self.gid();
        self.storey = self.add(format!("IFCBUILDINGSTOREY('{gid}',$,'{name}',$,$,#{},$,$,.ELEMENT.,0.)", self.site));
        self.storeys.push((self.storey, Vec::new()));
    }

    fn product(&mut self, kind: &str, name: &str, at: At, representation: &str, item: usize, last: &str) -> usize {
        let shape = self.add(format!("IFCSHAPEREPRESENTATION(#5,'Body','{representation}',(#{item}))"));
        let shape = self.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{shape}))"));
        let at = self.place(at);
        let place = self.add(format!("IFCLOCALPLACEMENT(#{},#{at})", self.site));
        let gid = self.gid();
        self.add(format!("{kind}('{gid}',$,'{name}',$,$,#{place},#{shape},$,{last})"))
    }

    fn drawn_out(&mut self, outline: Outline, height: f64) -> usize {
        let u = self.units;
        let middle = self.add("IFCCARTESIANPOINT((0.,0.))".into());
        let middle = self.add(format!("IFCAXIS2PLACEMENT2D(#{middle},$)"));
        let outline = self.add(match outline {
            Outline::Rectangle(x, y) => format!("IFCRECTANGLEPROFILEDEF(.AREA.,$,#{middle},{:.6},{:.6})", x * u, y * u),
            Outline::Circle(r) => format!("IFCCIRCLEPROFILEDEF(.AREA.,$,#{middle},{:.6})", r * u),
            Outline::Pipe(r, t) => format!("IFCCIRCLEHOLLOWPROFILEDEF(.AREA.,$,#{middle},{:.6},{:.6})", r * u, t * u),
        });
        let from = self.place(At::new([0.; 3]));
        let up = self.add("IFCDIRECTION((0.,0.,1.))".into());
        self.add(format!("IFCEXTRUDEDAREASOLID(#{outline},#{from},#{up},{:.6})", height * u))
    }

    /// An object drawn out of an outline, from `at` upwards. Gives its number.
    pub fn object(&mut self, kind: &str, name: &str, at: At, outline: Outline, height: f64) -> usize {
        let item = self.drawn_out(outline, height);
        let id = self.product(kind, name, at, "SweptSolid", item, ".NOTDEFINED.");
        if let Some((_, objects)) = self.storeys.last_mut() {
            objects.push(id);
        }
        id
    }

    /// An opening in `host`, drawn as an object is.
    pub fn opening(&mut self, host: usize, at: At, outline: Outline, height: f64) {
        let item = self.drawn_out(outline, height);
        let id = self.product("IFCOPENINGELEMENT", "Opening", at, "SweptSolid", item, ".OPENING.");
        let gid = self.gid();
        self.add(format!("IFCRELVOIDSELEMENT('{gid}',$,$,$,#{host},#{id})"));
    }

    /// An object given by triangles, with corners in its own metres.
    pub fn triangles(&mut self, kind: &str, name: &str, at: At, corners: &[[f64; 3]], faces: &[[usize; 3]], closed: bool) -> usize {
        let u = self.units;
        let list: Vec<String> = corners.iter().map(|p| format!("({:.6},{:.6},{:.6})", p[0] * u, p[1] * u, p[2] * u)).collect();
        let points = self.add(format!("IFCCARTESIANPOINTLIST3D(({}))", list.join(",")));
        let list: Vec<String> = faces.iter().map(|f| format!("({},{},{})", f[0] + 1, f[1] + 1, f[2] + 1)).collect();
        let item = self.add(format!("IFCTRIANGULATEDFACESET(#{points},$,{},({}),$)", if closed { ".T." } else { ".F." }, list.join(",")));
        let id = self.product(kind, name, at, "Tessellation", item, ".NOTDEFINED.");
        if let Some((_, objects)) = self.storeys.last_mut() {
            objects.push(id);
        }
        id
    }

    /// The GlobalId an object was given.
    pub fn global_id(object: usize) -> String {
        format!("{object:0>22}")
    }

    /// The text of the file.
    pub fn text(mut self) -> String {
        let storeys = std::mem::take(&mut self.storeys);
        for (storey, objects) in &storeys {
            let gid = self.gid();
            self.add(format!("IFCRELAGGREGATES('{gid}',$,$,$,#{},(#{storey}))", self.building));
            if !objects.is_empty() {
                let list: Vec<String> = objects.iter().map(|k| format!("#{k}")).collect();
                let gid = self.gid();
                self.add(format!("IFCRELCONTAINEDINSPATIALSTRUCTURE('{gid}',$,$,$,({}),#{storey})", list.join(",")));
            }
        }
        let data: Vec<String> = self.out.iter().enumerate().map(|(k, e)| format!("#{}={e};\n", k + 1)).collect();
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('ViewDefinition [ReferenceView]'),'2;1');\nFILE_NAME('made-up.ifc','2026-12-30T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
            data.concat()
        )
    }
}
