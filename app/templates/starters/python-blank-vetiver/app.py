"""__HOST__: a model served as an API with vetiver.

The model is fitted when the server starts; for one that takes long to fit, pin
it once (vetiver.vetiver_pin_write) and read it here instead.

/predict takes rows of the predictors as JSON; /metadata, /ping and the docs
come with vetiver.
"""
import pandas as pd
from sklearn.datasets import load_diabetes
from sklearn.linear_model import LinearRegression
from vetiver import VetiverAPI, VetiverModel

from log import log

PREDICTORS = ["bmi", "bp", "s5"]
data = load_diabetes(as_frame=True, scaled=False).frame
rows: pd.DataFrame = data[PREDICTORS]

fit = LinearRegression().fit(rows, data["target"])
model = VetiverModel(
    fit,
    model_name="__HOST__",
    prototype_data=rows,
    description="Diabetes progression after a year, from body mass index, blood pressure and s5 (log of serum triglycerides), fitted on scikit-learn's diabetes data",
)
log.info("model %s loaded: target ~ %s on %d rows", model.model_name, " + ".join(PREDICTORS), len(rows))

app = VetiverAPI(model, check_prototype=True).app
