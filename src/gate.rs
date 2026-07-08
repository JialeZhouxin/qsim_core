#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn mul(self, other: Self) -> Self {
        Self {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            re: self.re + other.re,
            im: self.im + other.im,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Gate {
    X {
        target: usize,
    },
    Y {
        target: usize,
    },
    Z {
        target: usize,
    },
    H {
        target: usize,
    },
    S {
        target: usize,
    },
    T {
        target: usize,
    },
    Sd {
        target: usize,
    },
    Td {
        target: usize,
    },
    Sx {
        target: usize,
    },
    Sy {
        target: usize,
    },
    I {
        target: usize,
    },
    CH {
        control: usize,
        target: usize,
    },
    CCZ {
        control_a: usize,
        control_b: usize,
        target: usize,
    },
    Rx {
        target: usize,
        theta: f64,
    },
    Ry {
        target: usize,
        theta: f64,
    },
    Rz {
        target: usize,
        theta: f64,
    },
    CX {
        control: usize,
        target: usize,
    },
    CZ {
        control: usize,
        target: usize,
    },
    CY {
        control: usize,
        target: usize,
    },
    Swap {
        a: usize,
        b: usize,
    },
    CCX {
        control_a: usize,
        control_b: usize,
        target: usize,
    },
    CSWAP {
        control: usize,
        a: usize,
        b: usize,
    },
    Matrix1 {
        target: usize,
        matrix: [Complex; 4],
    },
    Matrix2 {
        q0: usize,
        q1: usize,
        matrix: [Complex; 16],
    },
}
